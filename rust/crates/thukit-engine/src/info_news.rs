//! Read-only INFO news request profiles and strict JSON mapping.
//!
//! The INFO portal handoff and its cookie-aware transport live in the
//! existing INFO modules. This file deliberately stops at a relative request
//! plan and a cleaned news record: it does not own cookies, CSRF values,
//! absolute URLs, or HTML documents.
//!
//! The route family and field names are behavior evidence from the local
//! campus-services audit. Deployments may change the WebVPN prefix, source
//! identifiers, channel identifiers, or search labels, so those values are
//! either relative profile inputs or request inputs rather than hidden
//! constants.

use std::fmt;

/// The WebVPN mapping for the `ghxt` legacy news source. A read-only live
/// redirect identified this exact host, and the pinned THU Info policy has a
/// `ghxt` article selector. It is not a general WebVPN mapping permission.
pub(crate) const GHXT_MAPPING_ID: &str =
    "77726476706e69737468656265737421f7ff598869336153301c9aa596522b20a9a1d8152fdfaea2";

use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64_STANDARD};
use reqwest::Url;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use thiserror::Error;

use crate::info_session::InfoSessionAdapter;
use crate::session::SessionCoordinator;

const DEFAULT_LIST_PATH: &str = "/b/info/xxfb_fg/xnzx/template/more";
const DEFAULT_SEARCH_PATH: &str = "/b/xnzx/search/info/xxfb_fg/teacher/getMobilePageList";
const DEFAULT_DETAIL_PATH: &str = "/b/info/xxfb_fg/xnzx/template/detail";
const DEFAULT_ADD_FAVORITE_PATH: &str = "/b/info/gxfw_fg/common/addFavorite/XXFB";
const DEFAULT_REMOVE_FAVORITE_PATH: &str = "/b/info/gxfw_fg/common/delFavorite/XXFB";
const DEFAULT_ADD_SUBSCRIPTION_PATH: &str = "/b/info/gxfw_fg/common/addSubscribeCondition";
const DEFAULT_REMOVE_SUBSCRIPTION_PREFIX: &str = "/b/info/gxfw_fg/common/deleteSubscribeCondition";
const DEFAULT_SUBSCRIPTION_SCOPE: &str = "XXFB";
const DEFAULT_SUBSCRIPTION_CONDITION_FIELD: &str = "dygz";
const DEFAULT_SUBSCRIPTION_SCOPE_FIELD: &str = "mkid";
const DEFAULT_SUBSCRIPTION_CHANNEL_FIELD: &str = "lmid";
const DEFAULT_SUBSCRIPTION_SOURCE_FIELD: &str = "fbdwnm";
const DEFAULT_SUBSCRIPTION_KEYWORD_FIELD: &str = "bt";
const MAX_SUBSCRIPTION_KEYWORD_LENGTH: usize = 256;
const MAX_WRITE_BODY_BYTES: usize = 4096;
/// The largest answer a news write endpoint is read for.  It is public so the
/// session boundary that performs the dispatch can bound the same read.
pub const MAX_NEWS_WRITE_RESPONSE_BYTES: usize = 64 * 1024;
/// The one result string the service returns for an accepted write.
const WRITE_SUCCESS_RESULT: &str = "success";
const DEFAULT_CSRF_FIELD: &str = "_csrf";
const DEFAULT_LIST_OPERATION_FIELD: &str = "oType";
const DEFAULT_LIST_OPERATION_VALUE: &str = "xs";
const DEFAULT_LIST_SOURCE_FIELD: &str = "lydw";
const DEFAULT_LIST_CHANNEL_FIELD: &str = "lmid";
const DEFAULT_LIST_PAGE_FIELD: &str = "currentPage";
const DEFAULT_LIST_PAGE_SIZE_FIELD: &str = "length";
const DEFAULT_ALL_CHANNEL: &str = "all";
const DEFAULT_SEARCH_FORM_FIELD: &str = "esParamClass";
const DEFAULT_DETAIL_ID_FIELD: &str = "xxid";
const DEFAULT_DETAIL_PREVIEW_FIELD: &str = "preview";
const DEFAULT_MAX_PAGE_SIZE: u32 = 100;

/// AI translation endpoint for a single news item (`GET`/`POST ?xxid={xxid}`).
pub const NEWS_AI_TRANSLATE_PATH: &str = "/b/info/common/translate/aiTranslate";

/// Streaming AI translation endpoint for a single news item (`POST ?xxid={xxid}`, SSE).
pub const NEWS_AI_TRANSLATE_STREAM_PATH: &str = "/b/info/common/translate/aiTranslateStream";

/// Subcategory children lookup (`POST ?pxxflid={pxxflid}`).
pub const NEWS_SUBCATEGORY_CHILDREN_PATH: &str = "/b/info/xxfb_common/teacher/lmxxflb/getChild";

/// Batch focus/favorite status lookup (`POST ?xnzxIds={csv}`).
pub const NEWS_FOCUS_STATUS_PATH: &str = "/b/xnzx/search/info/xxfb_fg/common/getXnzxFocus";

/// Batch top/pinned status lookup (`POST ?xnzxIds={csv}`).
pub const NEWS_TOP_STATUS_PATH: &str = "/b/xnzx/search/info/xxfb_fg/common/getXxIsTop";

/// Batch news plain-text summaries lookup (`POST ?xnzxIds={csv}`).
pub const NEWS_SUMMARIES_PATH: &str = "/b/xnzx/search/info/xxfb_fg/common/getXnzxNr";

/// Student main news columns (`POST`).
pub const NEWS_STU_MAIN_COLUMNS_PATH: &str = "/b/info/xxfb_fg/xnzx/stu/getindex_mainLmmc";

/// Student right-side news sections (`POST`).
pub const NEWS_STU_RIGHT_SECTIONS_PATH: &str = "/b/info/xxfb_fg/xnzx/stu/getindex_right";

/// Department filter options for a news column (`GET ?lmid={lmid}`).
pub const NEWS_DEPARTMENTS_PATH: &str = "/b/info/xxfb_fg/xnzx/lm/getDwlistByLmid";

/// Subcategory filter options for a news column (`GET ?lmid={lmid}`).
pub const NEWS_SUBCATEGORIES_PATH: &str = "/b/info/xxfb_fg/xnzx/lm/getLmflListByLmid";

/// Column banner/carousel items (`GET ?lmid={lmid}`).
pub const NEWS_BANNER_PATH: &str = "/b/info/xxfb_fg/xnzx/getTBanner";

/// Default column ID used when fetching news banners.
pub const DEFAULT_NEWS_BANNER_LMID: &str = "LM_JS_SY_DH";

/// Paginated recent news feed (`POST ?oType={o_type}`).
pub const NEWS_RECENT_MORE_PATH: &str =
    "/b/xnzx/search/info/xxfb_fg/teacher/getRecentlyInfo/more";

/// Batch image/video media lookup for news items (`GET ?xnzxIds={csv}`).
pub const NEWS_MEDIA_PATH: &str =
    "/b/xnzx/search/info/xxfb_fg/common/getXnzxImageOrVideo";

/// The observed HTTP methods for the read-only news operations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NewsHttpMethod {
    Get,
    Post,
}

/// The response wrapper selected by a news request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NewsFeedKind {
    List,
    Search,
    Favorite,
    Subscription,
}

impl NewsFeedKind {
    fn collection_field(self) -> &'static str {
        match self {
            Self::List => "dataList",
            Self::Search | Self::Favorite | Self::Subscription => "resultsList",
        }
    }
}

/// Identifies one news operation without carrying a URL or session state.
///
/// The last four are the service's own write endpoints.  They are planned here
/// exactly like the reads: this module decides the relative path, the wire
/// fields and where the CSRF value goes, and nothing else.  Whether a write is
/// ever dispatched is the caller's decision, and each of them is dispatched at
/// most once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NewsOperation {
    List,
    Search,
    Detail,
    AddFavorite,
    RemoveFavorite,
    AddSubscription,
    RemoveSubscription,
}

impl NewsOperation {
    /// True for the operations that change state on the service.
    pub fn is_write(self) -> bool {
        matches!(
            self,
            Self::AddFavorite
                | Self::RemoveFavorite
                | Self::AddSubscription
                | Self::RemoveSubscription
        )
    }
}

/// Where the caller must add the CSRF value when it turns a plan into a
/// transport request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NewsParameterPlacement {
    Query,
    Form,
}

/// A CSRF requirement contains only the wire field name and placement.
///
/// The value is intentionally absent. The shared INFO transport or its
/// caller owns the cookie-derived token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewsCsrfRequirement {
    pub field: String,
    pub placement: NewsParameterPlacement,
}

/// A request plan with a relative path and non-secret parameters only.
///
/// The query and form collections do not contain a CSRF pair. A caller must
/// inject the value described by csrf at the final transport boundary.
#[derive(Clone, PartialEq, Eq)]
pub struct NewsRequestPlan {
    operation: NewsOperation,
    method: NewsHttpMethod,
    path: String,
    query: Vec<(String, String)>,
    form: Vec<(String, String)>,
    csrf: NewsCsrfRequirement,
}

impl NewsRequestPlan {
    pub fn operation(&self) -> NewsOperation {
        self.operation
    }

    pub fn method(&self) -> NewsHttpMethod {
        self.method
    }

    pub fn path(&self) -> &str {
        &self.path
    }

    pub fn query_parameters(&self) -> &[(String, String)] {
        &self.query
    }

    pub fn form_parameters(&self) -> &[(String, String)] {
        &self.form
    }

    pub fn csrf_requirement(&self) -> &NewsCsrfRequirement {
        &self.csrf
    }
}

impl fmt::Debug for NewsRequestPlan {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("NewsRequestPlan")
            .field("operation", &self.operation)
            .field("method", &self.method)
            .field("path", &self.path)
            .field("query", &RedactedParameters(&self.query))
            .field("form", &RedactedParameters(&self.form))
            .field("csrf", &self.csrf)
            .finish()
    }
}

/// Relative-path and wire-field configuration for the list endpoint.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewsListRouteProfile {
    pub path: String,
    pub operation_field: String,
    pub operation_value: String,
    pub source_field: String,
    pub channel_field: String,
    pub page_field: String,
    pub page_size_field: String,
    pub csrf_field: String,
    pub csrf_placement: NewsParameterPlacement,
}

/// Relative-path and wire-field configuration for the search endpoint.
///
/// The nested search object names are configurable because the endpoint is a
/// deployment detail. Their standard values are the names observed in the
/// audited profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewsSearchRouteProfile {
    pub path: String,
    pub csrf_field: String,
    pub csrf_placement: NewsParameterPlacement,
    pub form_field: String,
    pub params_object: String,
    pub filter_object: String,
    pub order_object: String,
    pub keyword_field: String,
    pub tag_field: String,
    pub category_field: String,
    pub channel_filter_field: String,
    pub sort_field: String,
    pub exact_match_field: String,
    pub page_field: String,
}

/// Relative-path and wire-field configuration for the detail handoff.
///
/// The detail response is intentionally not parsed here. The source evidence
/// includes HTML and linked documents, so a document policy must be designed
/// before it can become a stable DTO.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewsDetailRouteProfile {
    pub path: String,
    pub id_field: String,
    pub preview_field: String,
    pub csrf_field: String,
    pub csrf_placement: NewsParameterPlacement,
}

/// Relative-path and wire-field configuration for the two favorite writes.
///
/// The observed routes carry the article identifier as a path segment after a
/// fixed prefix, so only the prefix is configuration and the identifier is
/// never appended anywhere else.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewsFavoriteRouteProfile {
    pub add_prefix: String,
    pub remove_prefix: String,
    pub csrf_field: String,
    pub csrf_placement: NewsParameterPlacement,
}

/// Relative-path and wire-field configuration for the two subscription writes.
///
/// The add route takes one form field whose value is a JSON object, and the
/// remove route carries the rule identifier as a path segment followed by the
/// rule's scope.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewsSubscriptionRouteProfile {
    pub add_path: String,
    pub remove_prefix: String,
    pub scope: String,
    pub csrf_field: String,
    pub csrf_placement: NewsParameterPlacement,
    pub condition_field: String,
    pub scope_field: String,
    pub channel_field: String,
    pub source_field: String,
    pub keyword_field: String,
}

/// The independently configurable INFO news profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewsProfile {
    pub list: NewsListRouteProfile,
    pub search: NewsSearchRouteProfile,
    pub detail: NewsDetailRouteProfile,
    pub favorite: NewsFavoriteRouteProfile,
    pub subscription: NewsSubscriptionRouteProfile,
}

impl Default for NewsProfile {
    fn default() -> Self {
        Self::standard()
    }
}

impl NewsProfile {
    /// Returns the relative paths and field names supported by the static
    /// INFO/news evidence.
    pub fn standard() -> Self {
        Self {
            list: NewsListRouteProfile {
                path: DEFAULT_LIST_PATH.to_owned(),
                operation_field: DEFAULT_LIST_OPERATION_FIELD.to_owned(),
                operation_value: DEFAULT_LIST_OPERATION_VALUE.to_owned(),
                source_field: DEFAULT_LIST_SOURCE_FIELD.to_owned(),
                channel_field: DEFAULT_LIST_CHANNEL_FIELD.to_owned(),
                page_field: DEFAULT_LIST_PAGE_FIELD.to_owned(),
                page_size_field: DEFAULT_LIST_PAGE_SIZE_FIELD.to_owned(),
                csrf_field: DEFAULT_CSRF_FIELD.to_owned(),
                csrf_placement: NewsParameterPlacement::Query,
            },
            search: NewsSearchRouteProfile {
                path: DEFAULT_SEARCH_PATH.to_owned(),
                csrf_field: DEFAULT_CSRF_FIELD.to_owned(),
                csrf_placement: NewsParameterPlacement::Query,
                form_field: DEFAULT_SEARCH_FORM_FIELD.to_owned(),
                params_object: "params".to_owned(),
                filter_object: "filterParams".to_owned(),
                order_object: "orderMap".to_owned(),
                keyword_field: "bt".to_owned(),
                tag_field: "tag".to_owned(),
                category_field: "xxfl".to_owned(),
                channel_filter_field: "lmmcgroup".to_owned(),
                sort_field: "sort".to_owned(),
                exact_match_field: "matchExact".to_owned(),
                page_field: "currentPage".to_owned(),
            },
            detail: NewsDetailRouteProfile {
                path: DEFAULT_DETAIL_PATH.to_owned(),
                id_field: DEFAULT_DETAIL_ID_FIELD.to_owned(),
                preview_field: DEFAULT_DETAIL_PREVIEW_FIELD.to_owned(),
                csrf_field: DEFAULT_CSRF_FIELD.to_owned(),
                csrf_placement: NewsParameterPlacement::Query,
            },
            favorite: NewsFavoriteRouteProfile {
                add_prefix: DEFAULT_ADD_FAVORITE_PATH.to_owned(),
                remove_prefix: DEFAULT_REMOVE_FAVORITE_PATH.to_owned(),
                csrf_field: DEFAULT_CSRF_FIELD.to_owned(),
                csrf_placement: NewsParameterPlacement::Query,
            },
            subscription: NewsSubscriptionRouteProfile {
                add_path: DEFAULT_ADD_SUBSCRIPTION_PATH.to_owned(),
                remove_prefix: DEFAULT_REMOVE_SUBSCRIPTION_PREFIX.to_owned(),
                scope: DEFAULT_SUBSCRIPTION_SCOPE.to_owned(),
                csrf_field: DEFAULT_CSRF_FIELD.to_owned(),
                csrf_placement: NewsParameterPlacement::Query,
                condition_field: DEFAULT_SUBSCRIPTION_CONDITION_FIELD.to_owned(),
                scope_field: DEFAULT_SUBSCRIPTION_SCOPE_FIELD.to_owned(),
                channel_field: DEFAULT_SUBSCRIPTION_CHANNEL_FIELD.to_owned(),
                source_field: DEFAULT_SUBSCRIPTION_SOURCE_FIELD.to_owned(),
                keyword_field: DEFAULT_SUBSCRIPTION_KEYWORD_FIELD.to_owned(),
            },
        }
    }

    pub fn validate(&self) -> Result<(), NewsProfileError> {
        validate_path("list.path", &self.list.path)?;
        validate_path("search.path", &self.search.path)?;
        validate_path("detail.path", &self.detail.path)?;
        validate_path("favorite.add_prefix", &self.favorite.add_prefix)?;
        validate_path("favorite.remove_prefix", &self.favorite.remove_prefix)?;
        validate_path("subscription.add_path", &self.subscription.add_path)?;
        validate_path(
            "subscription.remove_prefix",
            &self.subscription.remove_prefix,
        )?;

        for (field, value) in [
            ("list.operation_field", self.list.operation_field.as_str()),
            ("list.source_field", self.list.source_field.as_str()),
            ("list.channel_field", self.list.channel_field.as_str()),
            ("list.page_field", self.list.page_field.as_str()),
            ("list.page_size_field", self.list.page_size_field.as_str()),
            ("list.csrf_field", self.list.csrf_field.as_str()),
            ("search.csrf_field", self.search.csrf_field.as_str()),
            ("search.form_field", self.search.form_field.as_str()),
            ("search.params_object", self.search.params_object.as_str()),
            ("search.filter_object", self.search.filter_object.as_str()),
            ("search.order_object", self.search.order_object.as_str()),
            ("search.keyword_field", self.search.keyword_field.as_str()),
            ("search.tag_field", self.search.tag_field.as_str()),
            ("search.category_field", self.search.category_field.as_str()),
            (
                "search.channel_filter_field",
                self.search.channel_filter_field.as_str(),
            ),
            ("search.sort_field", self.search.sort_field.as_str()),
            (
                "search.exact_match_field",
                self.search.exact_match_field.as_str(),
            ),
            ("search.page_field", self.search.page_field.as_str()),
            ("detail.id_field", self.detail.id_field.as_str()),
            ("detail.preview_field", self.detail.preview_field.as_str()),
            ("detail.csrf_field", self.detail.csrf_field.as_str()),
            ("favorite.csrf_field", self.favorite.csrf_field.as_str()),
            (
                "subscription.csrf_field",
                self.subscription.csrf_field.as_str(),
            ),
            (
                "subscription.condition_field",
                self.subscription.condition_field.as_str(),
            ),
            (
                "subscription.scope_field",
                self.subscription.scope_field.as_str(),
            ),
            (
                "subscription.channel_field",
                self.subscription.channel_field.as_str(),
            ),
            (
                "subscription.source_field",
                self.subscription.source_field.as_str(),
            ),
            (
                "subscription.keyword_field",
                self.subscription.keyword_field.as_str(),
            ),
            ("subscription.scope", self.subscription.scope.as_str()),
        ] {
            validate_wire_name(field, value)?;
        }

        if self.list.operation_value.trim().is_empty() {
            return Err(NewsProfileError::InvalidValue {
                field: "list.operation_value".to_owned(),
            });
        }
        validate_wire_value("list.operation_value", &self.list.operation_value)?;
        Ok(())
    }

    /// Builds a list GET plan. Source and channel values are caller-provided
    /// because their deployment-specific identifiers are not stable evidence.
    pub fn list_request(
        &self,
        page: u32,
        page_size: u32,
        source_id: Option<&str>,
        channel_id: Option<&str>,
    ) -> Result<NewsRequestPlan, NewsProfileError> {
        self.validate()?;
        validate_page(page)?;
        validate_page_size(page_size)?;
        let source = optional_wire_value("source_id", source_id)?;
        let channel = optional_wire_value("channel_id", channel_id)?;

        let query = vec![
            (
                self.list.operation_field.clone(),
                self.list.operation_value.clone(),
            ),
            (self.list.source_field.clone(), source.unwrap_or_default()),
            (
                self.list.channel_field.clone(),
                channel.unwrap_or_else(|| DEFAULT_ALL_CHANNEL.to_owned()),
            ),
            (self.list.page_field.clone(), page.to_string()),
            (self.list.page_size_field.clone(), page_size.to_string()),
        ];

        Ok(NewsRequestPlan {
            operation: NewsOperation::List,
            method: NewsHttpMethod::Get,
            path: self.list.path.clone(),
            query,
            form: Vec::new(),
            csrf: NewsCsrfRequirement {
                field: self.list.csrf_field.clone(),
                placement: self.list.csrf_placement,
            },
        })
    }

    /// Builds a search POST plan. The localized channel label, when present,
    /// is supplied by the caller from a parsed channel list or another
    /// deployment-owned mapping; this module does not hard-code one.
    pub fn search_request(
        &self,
        input: &NewsSearchInput,
    ) -> Result<NewsRequestPlan, NewsProfileError> {
        self.validate()?;
        validate_page(input.page)?;
        validate_wire_value("search.keyword", &input.keyword)?;
        let channel_filter = optional_wire_value(
            "search.channel_filter_label",
            input.channel_filter_label.as_deref(),
        )?;

        let mut params = Map::new();
        params.insert(
            self.search.keyword_field.clone(),
            Value::String(input.keyword.clone()),
        );
        params.insert(
            self.search.tag_field.clone(),
            Value::String(input.keyword.clone()),
        );
        params.insert(
            self.search.category_field.clone(),
            Value::String(input.keyword.clone()),
        );

        let mut filters = Map::new();
        if let Some(channel_filter) = channel_filter {
            filters.insert(
                self.search.channel_filter_field.clone(),
                Value::String(channel_filter),
            );
        }

        let mut ordering = Map::new();
        ordering.insert(
            self.search.sort_field.clone(),
            Value::String("time".to_owned()),
        );

        let mut payload = Map::new();
        payload.insert(self.search.params_object.clone(), Value::Object(params));
        payload.insert(self.search.filter_object.clone(), Value::Object(filters));
        payload.insert(self.search.order_object.clone(), Value::Object(ordering));
        payload.insert(
            self.search.exact_match_field.clone(),
            Value::String(if input.exact_match { "是" } else { "否" }.to_owned()),
        );
        payload.insert(
            self.search.page_field.clone(),
            Value::Number(input.page.into()),
        );
        let serialized = serde_json::to_string(&Value::Object(payload)).map_err(|error| {
            NewsProfileError::SearchParametersSerialization {
                message: error.to_string(),
            }
        })?;

        Ok(NewsRequestPlan {
            operation: NewsOperation::Search,
            method: NewsHttpMethod::Post,
            path: self.search.path.clone(),
            query: Vec::new(),
            form: vec![(self.search.form_field.clone(), serialized)],
            csrf: NewsCsrfRequirement {
                field: self.search.csrf_field.clone(),
                placement: self.search.csrf_placement,
            },
        })
    }

    /// Builds the observed detail GET plan. The response must be handled by a
    /// document/redirect policy outside this module.
    pub fn detail_request(&self, article_id: &str) -> Result<NewsRequestPlan, NewsProfileError> {
        self.validate()?;
        let article_id = required_article_id(article_id)?;
        let query = vec![
            (self.detail.id_field.clone(), article_id),
            (self.detail.preview_field.clone(), String::new()),
        ];

        Ok(NewsRequestPlan {
            operation: NewsOperation::Detail,
            method: NewsHttpMethod::Get,
            path: self.detail.path.clone(),
            query,
            form: Vec::new(),
            csrf: NewsCsrfRequirement {
                field: self.detail.csrf_field.clone(),
                placement: self.detail.csrf_placement,
            },
        })
    }

    /// Builds the plan that stores one article in the account's favorites.
    ///
    /// The identifier is a path segment of the service's own route, so any
    /// value that could extend or escape that path is refused before the plan
    /// is built.
    pub fn add_favorite_request(
        &self,
        article_id: &str,
    ) -> Result<NewsRequestPlan, NewsProfileError> {
        self.favorite_request(article_id, true)
    }

    /// Builds the plan that removes one article from the account's favorites.
    pub fn remove_favorite_request(
        &self,
        article_id: &str,
    ) -> Result<NewsRequestPlan, NewsProfileError> {
        self.favorite_request(article_id, false)
    }

    fn favorite_request(
        &self,
        article_id: &str,
        add: bool,
    ) -> Result<NewsRequestPlan, NewsProfileError> {
        self.validate()?;
        let (field, prefix, operation) = if add {
            (
                "favorite.article_id",
                &self.favorite.add_prefix,
                NewsOperation::AddFavorite,
            )
        } else {
            (
                "favorite.article_id",
                &self.favorite.remove_prefix,
                NewsOperation::RemoveFavorite,
            )
        };
        let article_id = required_path_segment(field, article_id)?;
        Ok(NewsRequestPlan {
            operation,
            method: NewsHttpMethod::Get,
            path: format!("{prefix}/{article_id}"),
            query: Vec::new(),
            form: Vec::new(),
            csrf: NewsCsrfRequirement {
                field: self.favorite.csrf_field.clone(),
                placement: self.favorite.csrf_placement,
            },
        })
    }

    /// Builds the plan that stores one subscription rule.
    ///
    /// The rule is a JSON object inside one form field, exactly as the
    /// reference sends it.  A rule that names neither a channel nor a source
    /// is refused here: the service cannot express it, so it is never sent.
    pub fn add_subscription_request(
        &self,
        draft: &NewsSubscriptionDraft,
    ) -> Result<NewsRequestPlan, NewsProfileError> {
        self.validate()?;
        let channel = optional_wire_value("subscription.channel", draft.channel_id.as_deref())?;
        let source = optional_wire_value("subscription.source", draft.source_id.as_deref())?;
        if channel.is_none() && source.is_none() {
            return Err(NewsProfileError::EmptySubscriptionCondition);
        }
        let keyword = draft.keyword.as_deref().unwrap_or_default();
        if keyword.chars().count() > MAX_SUBSCRIPTION_KEYWORD_LENGTH {
            return Err(NewsProfileError::InvalidValue {
                field: "subscription.keyword".to_owned(),
            });
        }
        validate_wire_value("subscription.keyword", keyword)?;

        let mut condition = Map::new();
        if let Some(channel) = channel {
            condition.insert(
                self.subscription.channel_field.clone(),
                Value::String(channel),
            );
        }
        if let Some(source) = source {
            condition.insert(
                self.subscription.source_field.clone(),
                Value::String(source),
            );
        }
        condition.insert(
            self.subscription.keyword_field.clone(),
            Value::String(keyword.to_owned()),
        );
        let serialized = serde_json::to_string(&Value::Object(condition)).map_err(|error| {
            NewsProfileError::SubscriptionSerialization {
                message: error.to_string(),
            }
        })?;
        if serialized.len() > MAX_WRITE_BODY_BYTES {
            return Err(NewsProfileError::SubscriptionTooLarge);
        }

        Ok(NewsRequestPlan {
            operation: NewsOperation::AddSubscription,
            method: NewsHttpMethod::Post,
            path: self.subscription.add_path.clone(),
            query: Vec::new(),
            form: vec![
                (self.subscription.condition_field.clone(), serialized),
                (
                    self.subscription.scope_field.clone(),
                    self.subscription.scope.clone(),
                ),
            ],
            csrf: NewsCsrfRequirement {
                field: self.subscription.csrf_field.clone(),
                placement: self.subscription.csrf_placement,
            },
        })
    }

    /// Builds the plan that removes one subscription rule.
    ///
    /// The rule identifier is a path segment, so it is validated as one; the
    /// scope is a fixed profile value the route requires.
    pub fn remove_subscription_request(
        &self,
        rule_id: &str,
    ) -> Result<NewsRequestPlan, NewsProfileError> {
        self.validate()?;
        let rule_id = required_path_segment("subscription.rule_id", rule_id)?;
        Ok(NewsRequestPlan {
            operation: NewsOperation::RemoveSubscription,
            method: NewsHttpMethod::Get,
            path: format!(
                "{}/{rule_id}/{}",
                self.subscription.remove_prefix, self.subscription.scope
            ),
            query: Vec::new(),
            form: Vec::new(),
            csrf: NewsCsrfRequirement {
                field: self.subscription.csrf_field.clone(),
                placement: self.subscription.csrf_placement,
            },
        })
    }
}

/// Input for the observed search form. It contains no session or transport
/// values.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewsSearchInput {
    pub keyword: String,
    pub channel_filter_label: Option<String>,
    pub exact_match: bool,
    pub page: u32,
}

impl NewsSearchInput {
    pub fn new(keyword: impl Into<String>, page: u32) -> Self {
        Self {
            keyword: keyword.into(),
            channel_filter_label: None,
            exact_match: false,
            page,
        }
    }

    pub fn with_channel_filter(mut self, label: impl Into<String>) -> Self {
        self.channel_filter_label = Some(label.into());
        self
    }

    pub fn with_exact_match(mut self, exact_match: bool) -> Self {
        self.exact_match = exact_match;
        self
    }
}

/// A caller's request to store one subscription rule.
///
/// It carries only the values the service stores in the rule.  The rule's
/// identifier is assigned by the service and is never supplied here.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NewsSubscriptionDraft {
    pub channel_id: Option<String>,
    pub source_id: Option<String>,
    pub keyword: Option<String>,
}

impl NewsSubscriptionDraft {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_channel(mut self, channel_id: impl Into<String>) -> Self {
        self.channel_id = Some(channel_id.into());
        self
    }

    pub fn with_source(mut self, source_id: impl Into<String>) -> Self {
        self.source_id = Some(source_id.into());
        self
    }

    pub fn with_keyword(mut self, keyword: impl Into<String>) -> Self {
        self.keyword = Some(keyword.into());
        self
    }
}

/// Errors found while validating a relative INFO/news profile or request
/// input.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum NewsProfileError {
    #[error("{field} must be a relative path without a query or fragment: {value}")]
    InvalidPath { field: String, value: String },

    #[error("{field} must be a non-empty wire field name: {value}")]
    InvalidWireName { field: String, value: String },

    #[error("{field} must not be empty or contain control characters")]
    InvalidValue { field: String },

    #[error("page must be at least 1")]
    InvalidPage,

    #[error("page size must be between 1 and {max}")]
    InvalidPageSize { max: u32 },

    #[error("search parameters could not be serialized: {message}")]
    SearchParametersSerialization { message: String },

    #[error("a subscription must name a channel or a source")]
    EmptySubscriptionCondition,

    #[error("subscription parameters could not be serialized: {message}")]
    SubscriptionSerialization { message: String },

    #[error("subscription parameters are past the supported size")]
    SubscriptionTooLarge,
}

fn validate_path(field: &str, path: &str) -> Result<(), NewsProfileError> {
    if !path.starts_with('/')
        || path.starts_with("//")
        || path.contains(['?', '#'])
        || path.contains("..")
        || path.contains("://")
        || path.contains('\\')
        || invalid_percent_encoding(path)
        || path_contains_encoded_escape(path)
        || path.chars().any(char::is_control)
    {
        return Err(NewsProfileError::InvalidPath {
            field: field.to_owned(),
            value: path.to_owned(),
        });
    }
    Ok(())
}

fn invalid_percent_encoding(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.iter().enumerate().any(|(index, byte)| {
        *byte == b'%'
            && (index + 2 >= bytes.len()
                || !bytes[index + 1].is_ascii_hexdigit()
                || !bytes[index + 2].is_ascii_hexdigit())
    })
}

fn path_contains_encoded_escape(path: &str) -> bool {
    // Validate the original escape spelling separately. Here we only look
    // for dangerous bytes introduced by one percent-decoding pass, then
    // repeat for nested escapes such as `%252e%252e`. This preserves ordinary
    // encoded punctuation while still rejecting an encoded traversal path.
    let mut candidate = path.to_owned();
    loop {
        if !candidate.as_bytes().contains(&b'%') {
            return false;
        }
        if invalid_percent_encoding(&candidate) {
            // A malformed escape at this later decoding level is a literal
            // result of a valid outer `%25` escape. The original caller has
            // already rejected malformed escapes in the supplied value.
            return false;
        }
        let bytes = candidate.as_bytes();
        if bytes.windows(3).any(|window| {
            window[0] == b'%'
                && hex_value(window[1])
                    .zip(hex_value(window[2]))
                    .is_some_and(|(high, low)| {
                        matches!((high << 4) | low, b'.' | b'/' | b'\\' | 0x00..=0x1f | 0x7f)
                    })
        }) {
            return true;
        }
        let Ok(decoded) = percent_decode(&candidate) else {
            return true;
        };
        if decoded == candidate {
            return false;
        }
        candidate = decoded;
    }
}

fn validate_wire_name(field: &str, value: &str) -> Result<(), NewsProfileError> {
    if value.trim().is_empty()
        || value
            .chars()
            .any(|character| character.is_control() || matches!(character, '&' | '=' | '?' | '#'))
    {
        return Err(NewsProfileError::InvalidWireName {
            field: field.to_owned(),
            value: value.to_owned(),
        });
    }
    Ok(())
}

fn validate_wire_value(field: &str, value: &str) -> Result<(), NewsProfileError> {
    if value.chars().any(char::is_control) {
        return Err(NewsProfileError::InvalidValue {
            field: field.to_owned(),
        });
    }
    Ok(())
}

fn required_wire_value(field: &str, value: &str) -> Result<String, NewsProfileError> {
    if value.trim().is_empty() {
        return Err(NewsProfileError::InvalidValue {
            field: field.to_owned(),
        });
    }
    validate_wire_value(field, value)?;
    Ok(value.trim().to_owned())
}

fn required_article_id(value: &str) -> Result<String, NewsProfileError> {
    let value = required_wire_value("article_id", value)?;
    if value.chars().any(|character| {
        character.is_whitespace()
            || matches!(
                character,
                '/' | '\\' | '?' | '#' | '&' | '=' | ':' | '<' | '>'
            )
    }) || invalid_percent_encoding(&value)
        || path_contains_encoded_escape(&value)
    {
        return Err(NewsProfileError::InvalidValue {
            field: "article_id".to_owned(),
        });
    }
    Ok(value)
}

/// Validates a value that will become one path segment of a relative route.
///
/// The allowed set is the intersection of what the service's identifiers look
/// like and what cannot change a path's shape: no separator, no query or
/// fragment delimiter, no percent escape, no whitespace, no control character.
fn required_path_segment(field: &str, value: &str) -> Result<String, NewsProfileError> {
    let value = required_wire_value(field, value)?;
    if value.len() > 128
        || value.chars().any(|character| {
            character.is_whitespace()
                || matches!(
                    character,
                    '/' | '\\' | '?' | '#' | '&' | '=' | ':' | '<' | '>' | '%' | '+'
                )
        })
    {
        return Err(NewsProfileError::InvalidValue {
            field: field.to_owned(),
        });
    }
    Ok(value)
}

/// What a news write endpoint's answer says about the write.
///
/// Only [`NewsWriteOutcome::Accepted`] means the service stored the change.
/// [`NewsWriteOutcome::Refused`] is the service's own refusal, and
/// [`NewsWriteOutcome::Unrecognized`] is an answer this module does not know
/// how to read.  The last two are never a success: a caller that dispatched
/// the write cannot tell whether it was applied, and must not send it again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NewsWriteOutcome {
    Accepted,
    Refused,
    LoginRequired,
    Unrecognized,
}

/// Reads the service's answer to a news write.
///
/// Every one of these endpoints answers a small JSON object and reports its own
/// acceptance as `result: "success"`.
pub fn classify_news_write(body: &str) -> NewsWriteOutcome {
    let trimmed = body.trim_start_matches('\u{feff}').trim();
    if trimmed.is_empty() || trimmed.len() > MAX_NEWS_WRITE_RESPONSE_BYTES {
        return NewsWriteOutcome::Unrecognized;
    }
    let Ok(value) = serde_json::from_str::<Value>(trimmed) else {
        return NewsWriteOutcome::Unrecognized;
    };
    let Some(root) = value.as_object() else {
        return NewsWriteOutcome::Unrecognized;
    };
    match inspect_news_envelope(root) {
        Ok(()) => {}
        Err(NewsEnvelopeError::LoginRequired) => return NewsWriteOutcome::LoginRequired,
        Err(NewsEnvelopeError::BusinessFailure { .. }) => return NewsWriteOutcome::Refused,
        Err(NewsEnvelopeError::Malformed(_)) => return NewsWriteOutcome::Unrecognized,
    }
    match root.get("result").and_then(Value::as_str) {
        Some(result) if result == WRITE_SUCCESS_RESULT => NewsWriteOutcome::Accepted,
        Some(_) => NewsWriteOutcome::Refused,
        None => NewsWriteOutcome::Unrecognized,
    }
}

fn optional_wire_value(
    field: &str,
    value: Option<&str>,
) -> Result<Option<String>, NewsProfileError> {
    value
        .map(|value| required_wire_value(field, value))
        .transpose()
}

fn validate_page(page: u32) -> Result<(), NewsProfileError> {
    if page == 0 {
        Err(NewsProfileError::InvalidPage)
    } else {
        Ok(())
    }
}

fn validate_page_size(page_size: u32) -> Result<(), NewsProfileError> {
    if page_size == 0 || page_size > DEFAULT_MAX_PAGE_SIZE {
        Err(NewsProfileError::InvalidPageSize {
            max: DEFAULT_MAX_PAGE_SIZE,
        })
    } else {
        Ok(())
    }
}

/// A cleaned article link. It remains opaque: callers must apply their own
/// redirect and allowed-origin policy before fetching it.
#[derive(Clone, PartialEq, Eq)]
pub struct NewsLink(String);

impl NewsLink {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for NewsLink {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_tuple("NewsLink")
            .field(&"[opaque]")
            .finish()
    }
}

/// A channel identifier supplied by the INFO response.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewsChannelId(String);

impl NewsChannelId {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// The stable news record exposed by the parser.
///
/// Unknown response fields are discarded. The article link is opaque and
/// redacted in Debug output; this module does not resolve or fetch it.
#[derive(Clone, PartialEq, Eq)]
pub struct NewsItem {
    pub id: String,
    pub title: String,
    pub link: NewsLink,
    pub published_at: String,
    pub source: String,
    pub topped: bool,
    pub channel: NewsChannelId,
    pub favorited: bool,
}

impl fmt::Debug for NewsItem {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("NewsItem")
            .field("id", &"[redacted]")
            .field("title", &self.title)
            .field("link", &self.link)
            .field("published_at", &self.published_at)
            .field("source", &self.source)
            .field("topped", &self.topped)
            .field("channel", &self.channel)
            .field("favorited", &self.favorited)
            .finish()
    }
}

/// A successful page with its operation kind and cleaned records.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewsPage {
    pub feed: NewsFeedKind,
    pub items: Vec<NewsItem>,
}

/// A normalized read-only INFO article detail.
///
/// The INFO API returns the article body as encoded HTML.  The body is
/// decoded here, while attachment identifiers are kept as data so a caller
/// cannot accidentally manufacture a URL containing the session CSRF token.
#[derive(Clone, PartialEq, Eq)]
pub struct NewsDetail {
    pub id: String,
    pub title: String,
    pub content_html: String,
    pub summary: String,
    pub attachments: Vec<NewsAttachment>,
}

impl fmt::Debug for NewsDetail {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("NewsDetail")
            .field("id", &"[redacted]")
            .field("title", &self.title)
            .field("content_html", &"[redacted]")
            .field("summary", &"[redacted]")
            .field("attachments", &self.attachments)
            .finish()
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct NewsAttachment {
    pub id: String,
    pub name: String,
}

impl fmt::Debug for NewsAttachment {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("NewsAttachment")
            .field("id", &"[redacted]")
            .field("name", &self.name)
            .finish()
    }
}

impl NewsPage {
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn classification(&self) -> NewsPageClassification {
        if self.items.is_empty() {
            NewsPageClassification::EmptyList
        } else {
            NewsPageClassification::Data
        }
    }
}

/// Explicit success classification for a page with zero or more records.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NewsPageClassification {
    Data,
    EmptyList,
}

/// The parser keeps an empty valid list distinct from a malformed response.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NewsParseOutcome {
    Data(NewsPage),
    EmptyList(NewsPage),
}

impl NewsParseOutcome {
    pub fn page(&self) -> &NewsPage {
        match self {
            Self::Data(page) | Self::EmptyList(page) => page,
        }
    }

    pub fn classification(&self) -> NewsPageClassification {
        match self {
            Self::Data(_) => NewsPageClassification::Data,
            Self::EmptyList(_) => NewsPageClassification::EmptyList,
        }
    }

    pub fn into_page(self) -> NewsPage {
        match self {
            Self::Data(page) | Self::EmptyList(page) => page,
        }
    }
}

/// HTML response classification without retaining the document.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NewsHtmlClassification {
    LoginPage,
    OtherHtml,
}

/// Structural errors in an otherwise JSON-shaped response.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum NewsPayloadError {
    #[error("response root must be an object")]
    RootNotObject,

    #[error("response object is missing")]
    MissingObject,

    #[error("response object must be an object")]
    ObjectNotObject,

    #[error("response is missing {field}")]
    MissingCollection { field: String },

    #[error("{field} must be an array")]
    CollectionNotArray { field: String },

    #[error("record at index {index} must be an object")]
    RecordNotObject { index: usize },

    #[error("record at index {index} is missing {field}")]
    MissingField { index: usize, field: String },

    #[error("record at index {index} field {field} must be {expected}")]
    WrongFieldType {
        index: usize,
        field: String,
        expected: &'static str,
    },

    #[error("record at index {index} field {field} is invalid: {reason}")]
    InvalidField {
        index: usize,
        field: String,
        reason: String,
    },

    #[error("result must be a string when present")]
    ResultNotString,

    #[error("success must be a boolean when present")]
    SuccessNotBoolean,
}

/// Errors at the news response boundary.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum NewsParseError {
    #[error("news response is an HTML login page")]
    HtmlLoginPage,

    #[error("news response indicates that the INFO login or session is required")]
    LoginRequired,

    #[error("news response is HTML and has no supported JSON record shape")]
    HtmlPage,

    #[error("news response JSON is malformed: {message}")]
    MalformedJson { message: String },

    #[error("news response payload is malformed: {source}")]
    MalformedPayload {
        #[source]
        source: NewsPayloadError,
    },

    #[error("news service returned a business failure: {message:?}")]
    BusinessFailure { message: Option<String> },

    #[error("news detail JSON is malformed: {message}")]
    DetailMalformedJson { message: String },

    #[error("news detail payload is malformed: {field}: {reason}")]
    DetailMalformedPayload { field: String, reason: String },

    #[error("news detail service returned a business failure: {message:?}")]
    DetailBusinessFailure { message: Option<String> },

    #[error("news catalog payload is malformed: {kind}")]
    CatalogMalformedPayload { kind: &'static str },

    #[error("news article link did not contain a usable xxid")]
    DetailLinkMissingId,

    #[error("news article file link did not contain a usable file id")]
    DetailLinkMissingFileId,

    #[error("news input `{field}` is invalid: {reason}")]
    InvalidInput { field: &'static str, reason: String },

    #[error("news session request failed: {message}")]
    Session { message: String },
}

/// Parses a list response with object.dataList.
pub fn parse_news_list(body: &str) -> Result<NewsParseOutcome, NewsParseError> {
    parse_news_page(body, NewsFeedKind::List)
}

/// Parses a search response with object.resultsList.
pub fn parse_news_search(body: &str) -> Result<NewsParseOutcome, NewsParseError> {
    parse_news_page(body, NewsFeedKind::Search)
}

/// Parses the JSON returned by the INFO detail endpoint.
///
/// The public reference client treats the detail endpoint as an API response
/// containing `object.xxDto`.  A 200 login document is rejected before JSON
/// parsing, so it can never be mistaken for an article with empty content.
pub fn parse_news_detail(body: &str) -> Result<NewsDetail, NewsParseError> {
    crate::telemetry::timing::measure_sync(crate::telemetry::timing::Phase::Decode, || {
        if let Some(classification) = classify_html(body) {
            return match classification {
                NewsHtmlClassification::LoginPage => Err(NewsParseError::HtmlLoginPage),
                NewsHtmlClassification::OtherHtml => Err(NewsParseError::HtmlPage),
            };
        }

        let json_body = body.trim_start_matches('\u{feff}');
        let root: Value = serde_json::from_str(json_body).map_err(|error| {
            NewsParseError::DetailMalformedJson {
                message: error.to_string(),
            }
        })?;
        let root_object = root
            .as_object()
            .ok_or_else(|| detail_malformed("root", "response root must be an object"))?;
        if let Err(error) = inspect_news_envelope(root_object) {
            return Err(match error {
                NewsEnvelopeError::Malformed(source) => match source {
                    NewsPayloadError::ResultNotString => {
                        detail_malformed("result", "result must be a string when present")
                    }
                    NewsPayloadError::SuccessNotBoolean => {
                        detail_malformed("success", "success must be a boolean when present")
                    }
                    source => detail_malformed("response", &source.to_string()),
                },
                NewsEnvelopeError::LoginRequired => NewsParseError::LoginRequired,
                NewsEnvelopeError::BusinessFailure { message } => {
                    NewsParseError::DetailBusinessFailure { message }
                }
            });
        }

        let object = root_object
            .get("object")
            .and_then(Value::as_object)
            .ok_or_else(|| detail_malformed("object", "object must be an object"))?;
        let dto = object
            .get("xxDto")
            .and_then(Value::as_object)
            .ok_or_else(|| detail_malformed("object.xxDto", "xxDto must be an object"))?;
        let title = detail_required_string(dto, "bt")?;
        let nr_was_null = matches!(dto.get("nr"), Some(Value::Null));
        let content = match dto.get("nr") {
            Some(Value::String(value)) => value.as_str(),
            Some(Value::Null) => dto
                .get("nr_show")
                .and_then(Value::as_str)
                .filter(|v| !v.trim().is_empty())
                .or_else(|| {
                    dto.get("nr_en")
                        .and_then(Value::as_str)
                        .filter(|v| !v.trim().is_empty())
                })
                .or_else(|| {
                    dto.get("zxurl")
                        .and_then(Value::as_str)
                        .filter(|v| !v.trim().is_empty())
                })
                .unwrap_or(""),
            _ => return Err(detail_required_string(dto, "nr").unwrap_err()),
        };
        // The reference uses HTML entity decoding, not decodeURIComponent.
        // A literal '%' in prose and percent escapes inside embedded URLs must
        // remain untouched; neither field is an encoded request parameter.
        let title = decode_html_entities_only(title)
            .and_then(|title| strip_html_markup(&title))
            .map(|title| collapse_whitespace(&title))
            .map_err(|reason| detail_malformed("object.xxDto.bt", &reason))?;
        if title.is_empty() || title.chars().any(char::is_control) {
            return Err(detail_malformed("object.xxDto.bt", "invalid title"));
        }
        let mut content_html = decode_html_entities_only(content)
            .map_err(|reason| detail_malformed("object.xxDto.nr", &reason))?;
        if content_html.trim().is_empty() {
            if nr_was_null {
                // External-link or attachment-only notices may return `nr: null`
                // without `nr_show`/`zxurl`; fall back to the already-validated title.
                content_html = title.clone();
            } else {
                return Err(detail_malformed("object.xxDto.nr", "content is empty"));
            }
        }
        validate_detail_html(&content_html)
            .map_err(|reason| detail_malformed("object.xxDto.nr", &reason))?;
        let summary = strip_html_markup(&content_html)
            .map(|value| collapse_whitespace(&value))
            .map_err(|reason| detail_malformed("object.xxDto.nr", &reason))?;
        // Some valid detail responses omit xxid. Keep the parser's id empty in
        // that case so the caller can fill it with the request's article_id. If
        // xxid is present, it must still be a non-empty normalized identifier.
        let id = if dto.contains_key("xxid") {
            let id = detail_required_string(dto, "xxid")?;
            normalize_identifier(id, "xxid")
                .map_err(|reason| detail_malformed("object.xxDto.xxid", &reason))?
        } else {
            String::new()
        };

        let attachments = match dto.get("fjs_template") {
            None | Some(Value::Null) => Vec::new(),
            Some(Value::Array(values)) => values
                .iter()
                .enumerate()
                .map(|(index, value)| parse_attachment(value, index))
                .collect::<Result<Vec<_>, _>>()?,
            Some(_) => {
                return Err(detail_malformed(
                    "object.xxDto.fjs_template",
                    "attachments must be an array or null",
                ));
            }
        };

        Ok(NewsDetail {
            id,
            title,
            content_html,
            summary,
            attachments,
        })
    })
}

/// Parses the HTML document returned by a legacy INFO news link.
///
/// The current INFO application normally exposes `var xxid` and the JSON
/// detail endpoint.  Older entries still point at department JSP/CMS pages,
/// however.  Those pages do not share one DOM shape, so this parser selects
/// an article heading and a content-bearing element from structural HTML
/// evidence.  It deliberately rejects a generic HTML document when it cannot
/// prove both pieces of article content.
pub fn parse_news_legacy_detail(body: &str) -> Result<NewsDetail, NewsParseError> {
    match classify_html(body) {
        Some(NewsHtmlClassification::LoginPage) => return Err(NewsParseError::HtmlLoginPage),
        Some(NewsHtmlClassification::OtherHtml) => {}
        None => return Err(NewsParseError::HtmlPage),
    }

    let elements =
        collect_legacy_elements(body).map_err(|reason| detail_malformed("legacy.html", &reason))?;
    let title = select_legacy_title(&elements)
        .ok_or_else(|| detail_malformed("legacy.title", "article title was not found"))?;
    let content = select_legacy_content(&elements, &title.text)
        .ok_or_else(|| detail_malformed("legacy.content", "article content was not found"))?;
    let content_html = sanitize_legacy_fragment(&content.html)
        .map_err(|reason| detail_malformed("legacy.content", &reason))?;
    if content_html.trim().is_empty() {
        return Err(detail_malformed(
            "legacy.content",
            "article content is empty",
        ));
    }
    validate_detail_html(&content_html)
        .map_err(|reason| detail_malformed("legacy.content", &reason))?;
    let summary =
        legacy_text(&content_html).map_err(|reason| detail_malformed("legacy.content", &reason))?;
    if summary.is_empty() || summary == title.text {
        return Err(detail_malformed(
            "legacy.content",
            "article content does not contain a distinct body",
        ));
    }

    Ok(NewsDetail {
        id: String::new(),
        title: title.text,
        content_html,
        summary,
        attachments: Vec::new(),
    })
}

/// Parses a PDF response from the INFO file stream route.
///
/// The bridge currently carries text fields, so a verified PDF is represented
/// by its base64 payload in `content_html`.  A PDF magic header and a terminal
/// `%%EOF` marker are both required; an arbitrary binary or an empty response
/// cannot become a successful detail.
pub fn parse_news_pdf(body: &[u8]) -> Result<NewsDetail, NewsParseError> {
    if let Ok(text) = std::str::from_utf8(body) {
        if let Some(classification) = classify_html(text) {
            return match classification {
                NewsHtmlClassification::LoginPage => Err(NewsParseError::HtmlLoginPage),
                NewsHtmlClassification::OtherHtml => Err(NewsParseError::HtmlPage),
            };
        }
    }
    if body.len() < 12
        || !body.starts_with(b"%PDF-")
        || !body
            .windows(b"%%EOF".len())
            .any(|window| window == b"%%EOF")
    {
        return Err(detail_malformed(
            "pdf",
            "response is not a complete PDF document",
        ));
    }

    Ok(NewsDetail {
        id: String::new(),
        title: "PdF".to_owned(),
        content_html: BASE64_STANDARD.encode(body),
        summary: "PdF".to_owned(),
        attachments: Vec::new(),
    })
}

/// Parses the JSON envelope used by the older system publication PDF route.
///
/// That route returns a non-empty `content` string instead of raw PDF bytes;
/// it is kept separate from the raw PDF parser so an arbitrary JSON object
/// cannot be promoted to a successful article.
pub fn parse_news_system_pdf(body: &str) -> Result<NewsDetail, NewsParseError> {
    if let Some(classification) = classify_html(body) {
        return match classification {
            NewsHtmlClassification::LoginPage => Err(NewsParseError::HtmlLoginPage),
            NewsHtmlClassification::OtherHtml => Err(NewsParseError::HtmlPage),
        };
    }
    let json_body = body.trim_start_matches('\u{feff}');
    let root: Value =
        serde_json::from_str(json_body).map_err(|error| NewsParseError::DetailMalformedJson {
            message: error.to_string(),
        })?;
    let root_object = root
        .as_object()
        .ok_or_else(|| detail_malformed("root", "response root must be an object"))?;
    if let Err(error) = inspect_news_envelope(root_object) {
        return Err(match error {
            NewsEnvelopeError::Malformed(source) => {
                detail_malformed("response", &source.to_string())
            }
            NewsEnvelopeError::LoginRequired => NewsParseError::LoginRequired,
            NewsEnvelopeError::BusinessFailure { message } => {
                NewsParseError::DetailBusinessFailure { message }
            }
        });
    }

    let content = root_object
        .get("content")
        .or_else(|| {
            root_object
                .get("object")
                .and_then(|value| value.get("content"))
        })
        .ok_or_else(|| detail_malformed("content", "content field is missing"))?
        .as_str()
        .ok_or_else(|| detail_malformed("content", "content field must be a string"))?;
    if content.trim().is_empty() {
        return Err(detail_malformed("content", "content is empty"));
    }

    let content_html = if content.trim_start().starts_with('<') {
        sanitize_legacy_fragment(content).map_err(|reason| detail_malformed("content", &reason))?
    } else {
        content.trim().to_owned()
    };
    if content_html.trim().is_empty() {
        return Err(detail_malformed("content", "content is empty"));
    }
    let summary = if content_html.trim_start().starts_with('<') {
        legacy_text(&content_html).map_err(|reason| detail_malformed("content", &reason))?
    } else {
        "PdF".to_owned()
    };

    Ok(NewsDetail {
        id: String::new(),
        title: "PdF".to_owned(),
        content_html,
        summary: if summary.is_empty() {
            "PdF".to_owned()
        } else {
            summary
        },
        attachments: Vec::new(),
    })
}

#[derive(Debug, Clone)]
struct LegacyElement {
    tag: String,
    attrs: String,
    html: String,
    text: String,
    order: usize,
}

struct OpenLegacyElement {
    tag: String,
    attrs: String,
    content_start: usize,
    order: usize,
}

fn select_legacy_title(elements: &[LegacyElement]) -> Option<LegacyElement> {
    elements
        .iter()
        .filter(|element| !element.text.is_empty() && element.text.chars().count() <= 512)
        .filter_map(|element| {
            let tag_score = match element.tag.as_str() {
                "h1" => 240,
                "h2" => 225,
                "h3" => 210,
                "h4" | "h5" | "h6" => 190,
                "title" => 70,
                _ => 0,
            };
            let attr_score = score_legacy_attributes(
                &element.attrs,
                &[
                    "title", "headline", "subject", "biaoti", "bt", "td1", "td4", "title_b",
                ],
            );
            let score = tag_score + attr_score;
            (score > 0).then(|| (score, std::cmp::Reverse(element.order), element.clone()))
        })
        .max_by(|left, right| left.0.cmp(&right.0).then_with(|| left.1.cmp(&right.1)))
        .map(|(_, _, element)| element)
}

fn select_legacy_content(elements: &[LegacyElement], title: &str) -> Option<LegacyElement> {
    elements
        .iter()
        .filter(|element| !element.text.is_empty() && element.text != title)
        .filter_map(|element| {
            let tag_score = match element.tag.as_str() {
                "article" => 260,
                "main" => 245,
                "section" => 175,
                "p" => 95,
                "td" => 65,
                "div" => 20,
                _ => 0,
            };
            let attr_score = score_legacy_attributes(
                &element.attrs,
                &[
                    "content",
                    "article",
                    "detail",
                    "concon",
                    "xqbox",
                    "field-item",
                    "wordsection",
                    "r_cont",
                    "sideleft",
                    "td1",
                    "td4",
                    "style1",
                ],
            );
            let table_score =
                if element.tag == "td" && element.attrs.to_ascii_lowercase().contains("colspan") {
                    100
                } else {
                    0
                };
            let length_score = element.text.chars().count().min(240) as i32 / 8;
            let score = tag_score + attr_score + table_score + length_score;
            (score > 0).then(|| (score, std::cmp::Reverse(element.order), element.clone()))
        })
        .max_by(|left, right| left.0.cmp(&right.0).then_with(|| left.1.cmp(&right.1)))
        .map(|(_, _, element)| element)
}

fn score_legacy_attributes(attrs: &str, markers: &[&str]) -> i32 {
    let lower = attrs.to_ascii_lowercase();
    markers
        .iter()
        .filter(|marker| lower.contains(**marker))
        .map(|marker| {
            if matches!(*marker, "content" | "article" | "detail" | "title") {
                150
            } else {
                90
            }
        })
        .sum()
}

fn collect_legacy_elements(body: &str) -> Result<Vec<LegacyElement>, String> {
    let mut elements = Vec::new();
    let mut stack = Vec::<OpenLegacyElement>::new();
    let mut cursor = 0;
    let mut order = 0;
    while let Some(relative_start) = body[cursor..].find('<') {
        let start = cursor + relative_start;
        if body[start..].starts_with("<!--") {
            let Some(relative_end) = body[start + 4..].find("-->") else {
                break;
            };
            cursor = start + 4 + relative_end + 3;
            continue;
        }
        let end = find_html_tag_end(body, start + 1)?;
        let raw = body[start + 1..end].trim();
        cursor = end + 1;
        if raw.is_empty() || raw.starts_with('!') || raw.starts_with('?') {
            continue;
        }
        let closing = raw.starts_with('/');
        let raw = raw.strip_prefix('/').unwrap_or(raw).trim_start();
        let Some(name_end) = raw
            .char_indices()
            .find(|(_, character)| {
                !character.is_ascii_alphanumeric() && !matches!(character, '-' | '_' | ':')
            })
            .map(|(index, _)| index)
            .unwrap_or_else(|| raw.len())
            .checked_sub(0)
        else {
            continue;
        };
        if name_end == 0 {
            continue;
        }
        let tag = raw[..name_end].to_ascii_lowercase();
        if closing {
            let Some(position) = stack.iter().rposition(|open| open.tag == tag) else {
                continue;
            };
            while stack.len() > position + 1 {
                stack.pop();
            }
            let Some(open) = stack.pop() else {
                continue;
            };
            if open.content_start <= start {
                let html = body[open.content_start..start].to_owned();
                let text = legacy_text(&html)?;
                elements.push(LegacyElement {
                    tag: open.tag,
                    attrs: open.attrs,
                    html,
                    text,
                    order: open.order,
                });
            }
            continue;
        }
        if is_void_html_tag(&tag) || raw.trim_end().ends_with('/') {
            continue;
        }
        stack.push(OpenLegacyElement {
            tag,
            attrs: raw[name_end..]
                .trim()
                .trim_end_matches('/')
                .trim()
                .to_owned(),
            content_start: end + 1,
            order,
        });
        order += 1;
    }
    Ok(elements)
}

fn find_html_tag_end(body: &str, start: usize) -> Result<usize, String> {
    let bytes = body.as_bytes();
    let mut quote = None;
    for index in start..bytes.len() {
        match (quote, bytes[index]) {
            (None, b'\'' | b'"') => quote = Some(bytes[index]),
            (Some(value), byte) if value == byte => quote = None,
            (None, b'>') => return Ok(index),
            _ => {}
        }
    }
    Err("HTML tag is not terminated".to_owned())
}

fn is_void_html_tag(tag: &str) -> bool {
    matches!(
        tag,
        "area"
            | "base"
            | "br"
            | "col"
            | "embed"
            | "hr"
            | "img"
            | "input"
            | "link"
            | "meta"
            | "param"
            | "source"
            | "track"
            | "wbr"
    )
}

fn legacy_text(value: &str) -> Result<String, String> {
    let value = drop_legacy_blocks(value);
    let value = strip_html_markup(&value)?;
    let value = decode_html_entities(&value)?;
    Ok(collapse_whitespace(&value))
}

fn drop_legacy_blocks(value: &str) -> String {
    let mut output = value.to_owned();
    for tag in [
        "script", "style", "noscript", "iframe", "object", "embed", "form",
    ] {
        loop {
            let lower = output.to_ascii_lowercase();
            let marker = format!("<{tag}");
            let Some(start) = lower.find(&marker) else {
                break;
            };
            let after_name = start + marker.len();
            if lower
                .as_bytes()
                .get(after_name)
                .is_some_and(|byte| byte.is_ascii_alphanumeric())
            {
                let next = after_name;
                if next >= output.len() {
                    break;
                }
                output.replace_range(start..next, "");
                continue;
            }
            let open_end = match lower[after_name..].find('>') {
                Some(relative) => after_name + relative + 1,
                None => {
                    output.truncate(start);
                    break;
                }
            };
            let close_marker = format!("</{tag}>");
            let end = lower[open_end..]
                .find(&close_marker)
                .map(|relative| open_end + relative + close_marker.len())
                .unwrap_or(output.len());
            output.replace_range(start..end, "");
        }
    }
    output
}

fn sanitize_legacy_fragment(value: &str) -> Result<String, String> {
    let value = drop_legacy_blocks(value);
    let allowed = [
        "a",
        "b",
        "blockquote",
        "br",
        "caption",
        "code",
        "em",
        "h1",
        "h2",
        "h3",
        "h4",
        "h5",
        "h6",
        "i",
        "li",
        "ol",
        "p",
        "pre",
        "section",
        "strong",
        "sub",
        "sup",
        "table",
        "tbody",
        "td",
        "tfoot",
        "th",
        "thead",
        "tr",
        "u",
        "ul",
    ];
    let mut output = String::with_capacity(value.len());
    let mut cursor = 0;
    while let Some(relative_start) = value[cursor..].find('<') {
        let start = cursor + relative_start;
        output.push_str(&value[cursor..start]);
        let end = find_html_tag_end(&value, start + 1)?;
        let raw = value[start + 1..end].trim();
        if raw.starts_with("!--") {
            cursor = end + 1;
            continue;
        }
        let closing = raw.starts_with('/');
        let raw = raw.strip_prefix('/').unwrap_or(raw).trim_start();
        let Some(name_end) = raw
            .char_indices()
            .find(|(_, character)| {
                !character.is_ascii_alphanumeric() && !matches!(character, '-' | '_' | ':')
            })
            .map(|(index, _)| index)
            .unwrap_or_else(|| raw.len())
            .checked_sub(0)
        else {
            cursor = end + 1;
            continue;
        };
        let tag = raw[..name_end].to_ascii_lowercase();
        if allowed.contains(&tag.as_str()) {
            if closing {
                output.push_str("</");
                output.push_str(&tag);
                output.push('>');
            } else if is_void_html_tag(&tag) {
                output.push('<');
                output.push_str(&tag);
                output.push('>');
            } else {
                output.push('<');
                output.push_str(&tag);
                output.push('>');
            }
        }
        cursor = end + 1;
    }
    output.push_str(&value[cursor..]);
    Ok(output)
}

fn detail_malformed(field: &str, reason: &str) -> NewsParseError {
    NewsParseError::DetailMalformedPayload {
        field: field.to_owned(),
        reason: reason.to_owned(),
    }
}

fn detail_required_string<'a>(
    object: &'a Map<String, Value>,
    field: &str,
) -> Result<&'a str, NewsParseError> {
    object
        .get(field)
        .ok_or_else(|| detail_malformed(field, "field is missing"))?
        .as_str()
        .ok_or_else(|| detail_malformed(field, "field must be a string"))
}

fn parse_attachment(value: &Value, index: usize) -> Result<NewsAttachment, NewsParseError> {
    let object = value.as_object().ok_or_else(|| {
        detail_malformed(
            &format!("object.xxDto.fjs_template[{index}]"),
            "attachment must be an object",
        )
    })?;
    let id = detail_required_string(object, "wjid")?;
    let name = detail_required_string(object, "wjmc")?;
    let id = normalize_identifier(id, "wjid")
        .map_err(|reason| detail_malformed("attachment.wjid", &reason))?;
    let name = normalize_plain_text(name, "wjmc")
        .map_err(|reason| detail_malformed("attachment.wjmc", &reason))?;
    Ok(NewsAttachment { id, name })
}

fn validate_detail_html(value: &str) -> Result<(), String> {
    if value
        .chars()
        .any(|character| character.is_control() && !matches!(character, '\n' | '\r' | '\t'))
    {
        return Err("content contains a control character".to_owned());
    }
    Ok(())
}

/// Parses one strict list or search JSON response.
///
/// A successful empty collection returns NewsParseOutcome::EmptyList. A
/// non-success result, login document, malformed JSON, missing collection, or
/// malformed record is never converted into an empty page.
pub fn parse_news_page(body: &str, feed: NewsFeedKind) -> Result<NewsParseOutcome, NewsParseError> {
    crate::telemetry::timing::measure_sync(crate::telemetry::timing::Phase::Decode, || {
        if let Some(classification) = classify_html(body) {
            return match classification {
                NewsHtmlClassification::LoginPage => Err(NewsParseError::HtmlLoginPage),
                NewsHtmlClassification::OtherHtml => Err(NewsParseError::HtmlPage),
            };
        }

        let json_body = body.trim_start_matches('\u{feff}');
        let root: Value =
            serde_json::from_str(json_body).map_err(|error| NewsParseError::MalformedJson {
                message: error.to_string(),
            })?;
        let root_object = root
            .as_object()
            .ok_or_else(|| malformed(NewsPayloadError::RootNotObject))?;

        if let Err(error) = inspect_news_envelope(root_object) {
            return Err(match error {
                NewsEnvelopeError::Malformed(source) => malformed(source),
                NewsEnvelopeError::LoginRequired => NewsParseError::LoginRequired,
                NewsEnvelopeError::BusinessFailure { message } => {
                    NewsParseError::BusinessFailure { message }
                }
            });
        }

        let object = root_object
            .get("object")
            .ok_or_else(|| malformed(NewsPayloadError::MissingObject))?
            .as_object()
            .ok_or_else(|| malformed(NewsPayloadError::ObjectNotObject))?;
        let collection_field = feed.collection_field();
        let collection = object
            .get(collection_field)
            .ok_or_else(|| {
                malformed(NewsPayloadError::MissingCollection {
                    field: collection_field.to_owned(),
                })
            })?
            .as_array()
            .ok_or_else(|| {
                malformed(NewsPayloadError::CollectionNotArray {
                    field: collection_field.to_owned(),
                })
            })?;

        let items = collection
            .iter()
            .enumerate()
            .map(|(index, value)| parse_news_item(value, index, feed))
            .collect::<Result<Vec<_>, _>>()
            .map_err(malformed)?;
        let page = NewsPage { feed, items };
        if page.is_empty() {
            Ok(NewsParseOutcome::EmptyList(page))
        } else {
            Ok(NewsParseOutcome::Data(page))
        }
    })
}

fn malformed(source: NewsPayloadError) -> NewsParseError {
    NewsParseError::MalformedPayload { source }
}

enum NewsEnvelopeError {
    Malformed(NewsPayloadError),
    LoginRequired,
    BusinessFailure { message: Option<String> },
}

fn inspect_news_envelope(root: &Map<String, Value>) -> Result<(), NewsEnvelopeError> {
    if let Some(result) = root.get("result") {
        let result = result
            .as_str()
            .ok_or_else(|| NewsEnvelopeError::Malformed(NewsPayloadError::ResultNotString))?;
        if !result.eq_ignore_ascii_case("success") {
            return Err(classify_business_failure(root, result));
        }
    }

    if let Some(success) = root.get("success") {
        match success {
            Value::Bool(true) => {}
            Value::Bool(false) => return Err(classify_business_failure(root, "success=false")),
            _ => {
                return Err(NewsEnvelopeError::Malformed(
                    NewsPayloadError::SuccessNotBoolean,
                ));
            }
        }
    }

    // Some deployments use an explicit `error` field instead of `result`.
    // Null and false mean that the field carries no failure; every other
    // value is an explicit failure signal and must never be ignored in front
    // of an otherwise empty collection.
    if let Some(error) = root.get("error") {
        match error {
            Value::Null | Value::Bool(false) => {}
            Value::Bool(true) => return Err(classify_business_failure(root, "error")),
            Value::String(value) if value.trim().is_empty() => {}
            Value::String(value) => return Err(classify_business_failure(root, value)),
            _ => return Err(classify_business_failure(root, "error")),
        }
    }

    // A few INFO deployments return a failure envelope with only `message`
    // or `msg`. The collection wrapper may still be present (and may even be
    // empty), so checking only the wrapper would turn an expired session into
    // a valid empty page. Ordinary informational text remains acceptable;
    // only explicit login or failure wording changes the state.
    for field in ["message", "msg"] {
        let Some(message) = root.get(field).and_then(Value::as_str) else {
            continue;
        };
        if is_login_marker(message) {
            return Err(NewsEnvelopeError::LoginRequired);
        }
        if is_failure_marker(message) {
            return Err(NewsEnvelopeError::BusinessFailure {
                message: business_message(root, message),
            });
        }
    }

    Ok(())
}

fn classify_business_failure(root: &Map<String, Value>, fallback: &str) -> NewsEnvelopeError {
    let message = business_message(root, fallback);
    let has_login_message = ["msg", "message", "error"].iter().any(|field| {
        root.get(*field)
            .and_then(Value::as_str)
            .is_some_and(is_login_marker)
    });
    if is_login_marker(fallback)
        || has_login_message
        || message.as_deref().is_some_and(is_login_marker)
    {
        NewsEnvelopeError::LoginRequired
    } else {
        NewsEnvelopeError::BusinessFailure { message }
    }
}

fn parse_news_item(
    value: &Value,
    index: usize,
    feed: NewsFeedKind,
) -> Result<NewsItem, NewsPayloadError> {
    let object = value
        .as_object()
        .ok_or(NewsPayloadError::RecordNotObject { index })?;
    let title = required_string(object, index, "bt")?;
    let link = required_string(object, index, "url")?;
    let id = required_string(object, index, "xxid")?;
    let published_at = required_string(object, index, "time")?;
    let source = required_string(object, index, "dwmc_show")?;
    let channel = required_string(object, index, "lmid")?;

    let title = normalize_title(title).map_err(|reason| NewsPayloadError::InvalidField {
        index,
        field: "bt".to_owned(),
        reason,
    })?;
    let link = normalize_link(link).map_err(|reason| NewsPayloadError::InvalidField {
        index,
        field: "url".to_owned(),
        reason,
    })?;
    let id = normalize_identifier(id, "xxid").map_err(|reason| NewsPayloadError::InvalidField {
        index,
        field: "xxid".to_owned(),
        reason,
    })?;
    let published_at =
        normalize_date(published_at).map_err(|reason| NewsPayloadError::InvalidField {
            index,
            field: "time".to_owned(),
            reason,
        })?;
    let source = normalize_plain_text(source, "dwmc_show").map_err(|reason| {
        NewsPayloadError::InvalidField {
            index,
            field: "dwmc_show".to_owned(),
            reason,
        }
    })?;
    let channel =
        normalize_identifier(channel, "lmid").map_err(|reason| NewsPayloadError::InvalidField {
            index,
            field: "lmid".to_owned(),
            reason,
        })?;

    let topped = parse_topped(object, index, feed)?;
    let favorited = object
        .get("sfsc")
        .ok_or_else(|| missing_field(index, "sfsc"))?
        .as_bool()
        .ok_or_else(|| wrong_type(index, "sfsc", "boolean"))?;

    Ok(NewsItem {
        id,
        title,
        link: NewsLink(link),
        published_at,
        source,
        topped,
        channel: NewsChannelId(channel),
        favorited,
    })
}

fn required_string<'a>(
    object: &'a Map<String, Value>,
    index: usize,
    field: &str,
) -> Result<&'a str, NewsPayloadError> {
    object
        .get(field)
        .ok_or_else(|| missing_field(index, field))?
        .as_str()
        .ok_or_else(|| wrong_type(index, field, "string"))
}

fn parse_topped(
    object: &Map<String, Value>,
    index: usize,
    feed: NewsFeedKind,
) -> Result<bool, NewsPayloadError> {
    if matches!(feed, NewsFeedKind::Favorite | NewsFeedKind::Subscription) {
        return Ok(false);
    }
    let value = object
        .get("yxzd")
        .ok_or_else(|| missing_field(index, "yxzd"))?;
    match (feed, value) {
        (NewsFeedKind::List, Value::String(value)) => Ok(value.contains("1-")),
        (NewsFeedKind::Search, Value::String(value)) => Ok(value.contains("1-")),
        (NewsFeedKind::Search, Value::Null) => Ok(false),
        (NewsFeedKind::Favorite | NewsFeedKind::Subscription, _) => Ok(false),
        (NewsFeedKind::List, _) => Err(wrong_type(index, "yxzd", "string")),
        (NewsFeedKind::Search, _) => Err(wrong_type(index, "yxzd", "string or null")),
    }
}

fn missing_field(index: usize, field: &str) -> NewsPayloadError {
    NewsPayloadError::MissingField {
        index,
        field: field.to_owned(),
    }
}

fn wrong_type(index: usize, field: &str, expected: &'static str) -> NewsPayloadError {
    NewsPayloadError::WrongFieldType {
        index,
        field: field.to_owned(),
        expected,
    }
}

fn business_message(root: &Map<String, Value>, result: &str) -> Option<String> {
    let message = ["msg", "message", "error"]
        .iter()
        .find_map(|field| root.get(*field).and_then(scalar_text));
    message
        .or_else(|| {
            let result = result.trim();
            (!result.is_empty()).then(|| result.to_owned())
        })
        .and_then(|message| sanitize_diagnostic(&message))
}

fn scalar_text(value: &Value) -> Option<String> {
    match value {
        Value::String(value) => Some(value.clone()),
        Value::Number(value) => Some(value.to_string()),
        Value::Bool(value) => Some(value.to_string()),
        Value::Null | Value::Array(_) | Value::Object(_) => None,
    }
}

fn sanitize_diagnostic(value: &str) -> Option<String> {
    let stripped = strip_html_markup(value).ok()?;
    let normalized = collapse_whitespace(&stripped);
    if normalized.is_empty() {
        return None;
    }
    let lowercase = normalized.to_ascii_lowercase();
    if [
        "csrf",
        "cookie",
        "password",
        "token",
        "secret",
        "ticket",
        "authorization",
        "sessionid",
    ]
    .iter()
    .any(|marker| lowercase.contains(marker))
    {
        return Some("[redacted diagnostic]".to_owned());
    }
    // Business messages are safe diagnostics, not a second response channel.
    // Refuse URL/query-like text and assignment syntax so a server cannot
    // echo a ticket, Cookie, CSRF value, or an entire request body through
    // the public error enum.
    if normalized.chars().any(|character| {
        matches!(
            character,
            '=' | '&' | '?' | '#' | '/' | '\\' | '%' | ':' | '`'
        )
    }) {
        return Some("[redacted diagnostic]".to_owned());
    }
    Some(normalized.chars().take(160).collect())
}

fn is_login_marker(value: &str) -> bool {
    let value = value.trim().to_ascii_lowercase();
    if ["login success", "登录成功", "认证成功", "会话有效"]
        .iter()
        .any(|marker| value == *marker)
        || value == "logged in"
    {
        return false;
    }
    [
        "not logged in",
        "unauthenticated",
        "login required",
        "authentication required",
        "please login",
        "please log in",
        "need login",
        "login timeout",
        "login failed",
        "authentication failed",
        "session expired",
        "session invalid",
        "unauthorized",
        "未登录",
        "请登录",
        "请先登录",
        "请重新登录",
        "需要登录",
        "登录失效",
        "登录超时",
        "登录失败",
        "未认证",
        "认证过期",
        "认证失效",
        "认证失败",
        "会话过期",
        "会话已过期",
        "会话失效",
        "会话已失效",
        "会话超时",
    ]
    .iter()
    .any(|marker| value.contains(marker))
}

fn is_failure_marker(value: &str) -> bool {
    let value = value.trim().to_ascii_lowercase();
    if value.is_empty()
        || [
            "success",
            "successful",
            "ok",
            "done",
            "completed",
            "成功",
            "完成",
            "正常",
        ]
        .iter()
        .any(|marker| value == *marker)
    {
        return false;
    }
    [
        "error",
        "failed",
        "failure",
        "fail",
        "forbidden",
        "denied",
        "invalid",
        "bad request",
        "错误",
        "失败",
        "异常",
        "拒绝",
        "禁止",
    ]
    .iter()
    .any(|marker| value.contains(marker))
}

fn classify_html(body: &str) -> Option<NewsHtmlClassification> {
    let trimmed = body.trim_start_matches('\u{feff}').trim_start();
    // A JSON response may contain a login marker in its diagnostic message.
    // Leave JSON-shaped documents to the JSON parser so business failures and
    // session failures retain their distinct classifications.
    if matches!(trimmed.as_bytes().first(), Some(b'{' | b'[' | b'"')) {
        return None;
    }
    if !trimmed.starts_with('<') {
        return has_plain_login_marker(trimmed).then_some(NewsHtmlClassification::LoginPage);
    }
    let lowercase = trimmed.to_ascii_lowercase();
    let compact = lowercase
        .chars()
        .filter(|character| !character.is_ascii_whitespace())
        .collect::<String>();
    let identity_form = contains_input_name(&compact, "i_user")
        && contains_input_name(&compact, "i_pass")
        && (compact.contains("password") || compact.contains("i_pass") || compact.contains("登录"));
    let generic_login_form = lowercase.contains("<form")
        && (lowercase.contains("password")
            || lowercase.contains("username")
            || lowercase.contains("登录"));
    let login_marker = identity_form || generic_login_form || has_plain_login_marker(&lowercase);
    Some(if login_marker {
        NewsHtmlClassification::LoginPage
    } else {
        NewsHtmlClassification::OtherHtml
    })
}

fn has_plain_login_marker(value: &str) -> bool {
    let value = value.to_ascii_lowercase();
    [
        "/do/off/ui/auth/login",
        "登录失效",
        "登录超时",
        "会话已过期",
        "会话已失效",
        "请先登录",
        "请重新登录",
        "未登录",
        "请登录",
        "session expired",
        "login required",
        "authentication required",
    ]
    .iter()
    .any(|marker| value.contains(marker))
}

fn contains_input_name(body: &str, name: &str) -> bool {
    [
        format!("name=\"{name}\""),
        format!("name='{name}'"),
        format!("name={name}"),
    ]
    .iter()
    .any(|candidate| body.contains(candidate))
}

fn normalize_identifier(value: &str, field: &str) -> Result<String, String> {
    let value = decode_encoded_text(value)?;
    let value = collapse_whitespace(&value);
    if value.is_empty() {
        return Err(format!("{field} is empty"));
    }
    if value.chars().any(char::is_control) {
        return Err(format!("{field} contains a control character"));
    }
    Ok(value)
}

fn normalize_plain_text(value: &str, field: &str) -> Result<String, String> {
    let value = decode_encoded_text(value)?;
    let value = collapse_whitespace(&value);
    if value.is_empty() {
        return Err(format!("{field} is empty"));
    }
    if value.chars().any(char::is_control) {
        return Err(format!("{field} contains a control character"));
    }
    Ok(value)
}

fn normalize_title(value: &str) -> Result<String, String> {
    let value = decode_encoded_text(value)?;
    let value = strip_html_markup(&value)?;
    let value = collapse_whitespace(&value);
    if value.is_empty() {
        return Err("title is empty".to_owned());
    }
    if value.chars().any(char::is_control) {
        return Err("title contains a control character".to_owned());
    }
    Ok(value)
}

fn normalize_link(value: &str) -> Result<String, String> {
    // The news list URL is an HTML-escaped opaque link. Decode entities so
    // `&amp;` becomes a query separator, but retain percent escapes such as
    // `%26` and `%2F`; decoding those here changes the URL's query/path
    // boundaries before the transport gets to resolve the link.
    let value = decode_html_entities_only(value)?;
    let value = value.trim();
    if value.is_empty() {
        return Err("link is empty".to_owned());
    }
    if value.chars().any(char::is_control) {
        return Err("link contains a control character".to_owned());
    }
    if invalid_percent_encoding(value) {
        return Err("link contains an invalid percent escape".to_owned());
    }

    // The parser does not choose the final allowed origin; that remains the
    // responsibility of info_session. It does, however, establish a safe URL
    // boundary so a later layer never receives a javascript/data link,
    // network-path reference, userinfo, fragment, or traversal path as if it
    // were an ordinary article link.
    if let Ok(url) = Url::parse(value) {
        if !matches!(url.scheme(), "http" | "https") {
            return Err("link scheme is not http or https".to_owned());
        }
        if url.host_str().is_none()
            || !url.username().is_empty()
            || url.password().is_some()
            || url
                .fragment()
                .is_some_and(|fragment| !is_safe_publication_fragment(fragment))
        {
            return Err("link absolute URL has an unsafe origin or fragment".to_owned());
        }
        if unsafe_link_path(url.path()) {
            return Err("link path is unsafe".to_owned());
        }
    } else {
        if !value.starts_with('/') || value.starts_with("//") {
            return Err("link must be an origin-relative path or http(s) URL".to_owned());
        }
        let (without_fragment, fragment) = match value.split_once('#') {
            Some((without_fragment, fragment))
                if is_safe_publication_fragment(fragment) && !fragment.contains('#') =>
            {
                (without_fragment, Some(fragment))
            }
            Some(_) => return Err("link contains an unsafe fragment".to_owned()),
            None => (value, None),
        };
        let path = without_fragment
            .split_once('?')
            .map_or(without_fragment, |(path, _)| path);
        if unsafe_link_path(path) {
            return Err("link path is unsafe".to_owned());
        }
        if let Some(fragment) = fragment {
            if fragment.is_empty() {
                return Err("link fragment is empty".to_owned());
            }
        }
    }
    Ok(value.to_owned())
}

fn is_safe_publication_fragment(fragment: &str) -> bool {
    let Some(identifier) = fragment.strip_prefix("/publish/") else {
        return false;
    };
    !identifier.is_empty()
        && !identifier.contains('/')
        && !identifier.contains(['?', '#', '&', '='])
        && !identifier.chars().any(|character| {
            character.is_control() || character.is_whitespace() || character == '\\'
        })
        && !invalid_percent_encoding(identifier)
        && !path_contains_encoded_escape(identifier)
}

fn unsafe_link_path(path: &str) -> bool {
    path.contains(['\\', '?', '#'])
        || path.chars().any(char::is_control)
        || invalid_percent_encoding(path)
        || path_contains_encoded_escape(path)
        || path.split('/').any(|segment| matches!(segment, "." | ".."))
}

fn normalize_date(value: &str) -> Result<String, String> {
    let value = decode_encoded_text(value)?;
    let mut value = collapse_whitespace(&value)
        .replace('：', ":")
        .replace('／', "/");
    if value.len() > 11
        && matches!(value.as_bytes().get(10), Some(b'T' | b't'))
        && value.as_bytes().get(9).is_some_and(u8::is_ascii_digit)
        && value.as_bytes().get(11).is_some_and(u8::is_ascii_digit)
    {
        value.replace_range(10..11, " ");
    }
    let value = collapse_whitespace(&value);
    if value.is_empty() {
        return Err("published date is empty".to_owned());
    }
    if value.chars().any(char::is_control) {
        return Err("published date contains a control character".to_owned());
    }
    Ok(value)
}

fn decode_encoded_text(value: &str) -> Result<String, String> {
    let value = percent_decode(value)?;
    decode_html_entities(&value)
}

fn decode_html_entities_only(value: &str) -> Result<String, String> {
    decode_html_entities(value)
}

fn percent_decode(value: &str) -> Result<String, String> {
    let bytes = value.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] != b'%' {
            decoded.push(bytes[index]);
            index += 1;
            continue;
        }
        if index + 2 >= bytes.len() {
            return Err("incomplete percent escape".to_owned());
        }
        let high =
            hex_value(bytes[index + 1]).ok_or_else(|| "invalid percent escape".to_owned())?;
        let low = hex_value(bytes[index + 2]).ok_or_else(|| "invalid percent escape".to_owned())?;
        decoded.push((high << 4) | low);
        index += 3;
    }
    String::from_utf8(decoded).map_err(|_| "percent-decoded value is not UTF-8".to_owned())
}

fn hex_value(value: u8) -> Option<u8> {
    match value {
        b'0'..=b'9' => Some(value - b'0'),
        b'a'..=b'f' => Some(value - b'a' + 10),
        b'A'..=b'F' => Some(value - b'A' + 10),
        _ => None,
    }
}

fn decode_html_entities(value: &str) -> Result<String, String> {
    let mut output = String::with_capacity(value.len());
    let mut index = 0;
    while index < value.len() {
        if value.as_bytes()[index] != b'&' {
            let character = value[index..]
                .chars()
                .next()
                .ok_or_else(|| "invalid UTF-8 boundary".to_owned())?;
            output.push(character);
            index += character.len_utf8();
            continue;
        }

        let Some(relative_end) = value[index + 1..].find(';') else {
            output.push('&');
            index += 1;
            continue;
        };
        let end = index + 1 + relative_end;
        let entity = &value[index + 1..end];
        if entity.is_empty() || entity.len() > 32 {
            output.push('&');
            index += 1;
            continue;
        }
        if let Some(character) = decode_entity(entity)? {
            output.push(character);
        } else {
            output.push_str(&value[index..=end]);
        }
        index = end + 1;
    }
    Ok(output)
}

fn decode_entity(entity: &str) -> Result<Option<char>, String> {
    let character = match entity {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        "nbsp" => Some(' '),
        "mdash" => Some('—'),
        "ndash" => Some('–'),
        "ldquo" => Some('“'),
        "rdquo" => Some('”'),
        "lsquo" => Some('‘'),
        "rsquo" => Some('’'),
        "hellip" => Some('…'),
        "middot" => Some('·'),
        "bull" => Some('•'),
        "times" => Some('×'),
        "copy" => Some('©'),
        "reg" => Some('®'),
        "ensp" | "emsp" | "thinsp" => Some(' '),
        _ if entity.starts_with("#x") || entity.starts_with("#X") => {
            let value = u32::from_str_radix(&entity[2..], 16)
                .map_err(|_| "invalid hexadecimal HTML entity".to_owned())?;
            char::from_u32(value)
                .ok_or_else(|| "invalid HTML entity code point".to_owned())?
                .into()
        }
        _ if entity.starts_with('#') => {
            let value = entity[1..]
                .parse::<u32>()
                .map_err(|_| "invalid decimal HTML entity".to_owned())?;
            char::from_u32(value)
                .ok_or_else(|| "invalid HTML entity code point".to_owned())?
                .into()
        }
        _ => None,
    };
    Ok(character)
}

fn strip_html_markup(value: &str) -> Result<String, String> {
    let mut output = String::with_capacity(value.len());
    let mut index = 0;
    while index < value.len() {
        if value.as_bytes()[index] != b'<' {
            let character = value[index..]
                .chars()
                .next()
                .ok_or_else(|| "invalid UTF-8 boundary".to_owned())?;
            output.push(character);
            index += character.len_utf8();
            continue;
        }
        let Some(relative_end) = value[index + 1..].find('>') else {
            return Err("unterminated HTML markup".to_owned());
        };
        output.push(' ');
        index = index + 1 + relative_end + 1;
    }
    Ok(output)
}

fn collapse_whitespace(value: &str) -> String {
    let mut output = String::with_capacity(value.len());
    let mut pending_space = false;
    for character in value.chars() {
        if character.is_whitespace() {
            pending_space = !output.is_empty();
            continue;
        }
        if pending_space {
            output.push(' ');
            pending_space = false;
        }
        output.push(character);
    }
    output.trim().to_owned()
}

struct RedactedParameters<'a>(&'a [(String, String)]);

impl fmt::Debug for RedactedParameters<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_list()
            .entries(self.0.iter().map(|(name, _value)| DebugParameter { name }))
            .finish()
    }
}

struct DebugParameter<'a> {
    name: &'a str,
}

impl fmt::Debug for DebugParameter<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Parameter")
            .field("name", &self.name)
            .field("value", &"[redacted]")
            .finish()
    }
}

#[path = "info_news_legacy_policy.rs"]
mod legacy_policy;
pub(crate) use legacy_policy::parse_news_legacy_detail_for_url;

#[path = "info_news_catalog.rs"]
mod catalog;
pub(crate) use catalog::channels_observed_on_news_page;
pub use catalog::{NewsChannelOption, NewsSourceOption, parse_news_sources};

#[path = "info_news_personal.rs"]
mod personal;
pub use personal::{
    MAX_FAVORITE_PAGES, NewsFavoritePage, NewsSubscriptionRule, parse_news_favorite_page,
    parse_news_subscription_page, parse_news_subscriptions,
};


// ---------------------------------------------------------------------------
// Extended INFO News endpoints: AI translate, filters, banner, recent, media
// ---------------------------------------------------------------------------

/// Translated title and content returned by [`NEWS_AI_TRANSLATE_PATH`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewsTranslation {
    pub xxid: String,
    pub title: String,
    pub content_html: String,
    pub content_text: String,
    pub source_language: Option<String>,
    pub target_language: Option<String>,
}

/// Publishing department filter option returned by [`NEWS_DEPARTMENTS_PATH`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewsDepartmentOption {
    pub id: String,
    pub name: String,
    pub count: Option<u64>,
}

/// Subcategory filter option returned by [`NEWS_SUBCATEGORIES_PATH`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewsSubcategoryOption {
    pub id: String,
    pub name: String,
    pub parent_id: Option<String>,
}

/// Banner/carousel entry returned by [`NEWS_BANNER_PATH`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewsBannerItem {
    pub id: String,
    pub title: String,
    pub image_url: Option<String>,
    pub link_url: Option<String>,
    pub sort_order: Option<i64>,
}

/// Image or video media attachment returned by [`NEWS_MEDIA_PATH`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewsMediaItem {
    pub xxid: String,
    pub media_type: String,
    pub url: String,
    pub cover_url: Option<String>,
    pub title: Option<String>,
}

fn validate_news_query_token(field: &'static str, raw: &str) -> Result<String, NewsParseError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(NewsParseError::InvalidInput {
            field,
            reason: "must not be empty".to_owned(),
        });
    }
    if trimmed.len() > 128 {
        return Err(NewsParseError::InvalidInput {
            field,
            reason: "exceeds maximum length of 128 characters".to_owned(),
        });
    }
    if trimmed
        .chars()
        .any(|c| c.is_control() || matches!(c, '/' | '\\' | '?' | '#' | '&'))
    {
        return Err(NewsParseError::InvalidInput {
            field,
            reason: "contains forbidden characters".to_owned(),
        });
    }
    Ok(trimmed.to_owned())
}

fn parse_news_json_envelope(body: &str, kind: &'static str) -> Result<Value, NewsParseError> {
    if let Some(classification) = classify_html(body) {
        return match classification {
            NewsHtmlClassification::LoginPage => Err(NewsParseError::HtmlLoginPage),
            NewsHtmlClassification::OtherHtml => Err(NewsParseError::HtmlPage),
        };
    }
    let json_body = body.trim_start_matches('\u{feff}').trim();
    if json_body.is_empty() {
        return Err(NewsParseError::CatalogMalformedPayload { kind });
    }
    let root: Value = serde_json::from_str(json_body).map_err(|error| {
        NewsParseError::MalformedJson {
            message: error.to_string(),
        }
    })?;
    if let Some(root_obj) = root.as_object() {
        if let Err(err) = inspect_news_envelope(root_obj) {
            return Err(match err {
                NewsEnvelopeError::LoginRequired => NewsParseError::LoginRequired,
                NewsEnvelopeError::BusinessFailure { message } => {
                    NewsParseError::BusinessFailure { message }
                }
                NewsEnvelopeError::Malformed(_) => {
                    NewsParseError::CatalogMalformedPayload { kind }
                }
            });
        }
    }
    Ok(root)
}

fn news_opt_str(obj: &Map<String, Value>, keys: &[&str]) -> Option<String> {
    for key in keys {
        if let Some(val) = obj.get(*key) {
            if let Some(text) = scalar_text(val) {
                let cleaned = collapse_whitespace(&text);
                if !cleaned.is_empty() {
                    return Some(cleaned);
                }
            }
        }
    }
    None
}

fn news_opt_raw_str(obj: &Map<String, Value>, keys: &[&str]) -> Option<String> {
    for key in keys {
        if let Some(val) = obj.get(*key).and_then(Value::as_str) {
            let trimmed = val.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_owned());
            }
        }
    }
    None
}

fn news_opt_u64(obj: &Map<String, Value>, keys: &[&str]) -> Option<u64> {
    for key in keys {
        if let Some(val) = obj.get(*key) {
            if let Some(n) = val.as_u64() {
                return Some(n);
            }
            if let Some(s) = val.as_str() {
                if let Ok(n) = s.trim().parse::<u64>() {
                    return Some(n);
                }
            }
        }
    }
    None
}

fn news_opt_i64(obj: &Map<String, Value>, keys: &[&str]) -> Option<i64> {
    for key in keys {
        if let Some(val) = obj.get(*key) {
            if let Some(n) = val.as_i64() {
                return Some(n);
            }
            if let Some(s) = val.as_str() {
                if let Ok(n) = s.trim().parse::<i64>() {
                    return Some(n);
                }
            }
        }
    }
    None
}

fn extract_news_array<'a>(root: &'a Value, keys: &[&str]) -> Option<&'a [Value]> {
    if let Some(arr) = root.as_array() {
        return Some(arr.as_slice());
    }
    let obj = root.as_object()?;
    for key in ["object", "data", "result"] {
        if let Some(inner) = obj.get(key) {
            if let Some(arr) = inner.as_array() {
                return Some(arr.as_slice());
            }
            if let Some(inner_obj) = inner.as_object() {
                for k in keys {
                    if let Some(arr) = inner_obj.get(*k).and_then(Value::as_array) {
                        return Some(arr.as_slice());
                    }
                }
            }
        }
    }
    for k in keys {
        if let Some(arr) = obj.get(*k).and_then(Value::as_array) {
            return Some(arr.as_slice());
        }
    }
    None
}

fn strip_html_for_translation(html: &str) -> String {
    let mut output = String::with_capacity(html.len());
    let mut index = 0;
    while index < html.len() {
        if html.as_bytes()[index] != b'<' {
            if let Some(ch) = html[index..].chars().next() {
                output.push(ch);
                index += ch.len_utf8();
                continue;
            }
            break;
        }
        let Some(relative_end) = html[index + 1..].find('>') else {
            output.push_str(&html[index..]);
            break;
        };
        let tag_inner = html[index + 1..index + 1 + relative_end].trim();
        let tag_name = tag_inner
            .trim_start_matches('/')
            .split(|c: char| c.is_whitespace() || c == '/')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        if matches!(
            tag_name.as_str(),
            "p" | "div" | "br" | "li" | "tr" | "td" | "th" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "section" | "article" | "blockquote"
        ) {
            output.push(' ');
        }
        index = index + 1 + relative_end + 1;
    }
    collapse_whitespace(&output)
}

/// Parses an AI translation response from [`NEWS_AI_TRANSLATE_PATH`].
pub fn parse_news_translation(
    body: &str,
    fallback_xxid: &str,
) -> Result<NewsTranslation, NewsParseError> {
    const KIND: &str = "ai_translate";
    let root = parse_news_json_envelope(body, KIND)?;
    let root_obj = root
        .as_object()
        .ok_or(NewsParseError::CatalogMalformedPayload { kind: KIND })?;

    let container = root_obj
        .get("object")
        .or_else(|| root_obj.get("data"))
        .and_then(Value::as_object)
        .unwrap_or(root_obj);

    let title = news_opt_str(
        container,
        &[
            "bt",
            "title",
            "translateTitle",
            "translatedTitle",
            "ywbt",
            "btEn",
            "enTitle",
        ],
    )
    .unwrap_or_default();

    let raw_content = news_opt_raw_str(
        container,
        &[
            "nr",
            "content",
            "translateContent",
            "translatedContent",
            "ywnr",
            "nrEn",
            "enContent",
            "xxnr",
        ],
    )
    .unwrap_or_default();

    if title.is_empty() && raw_content.is_empty() {
        return Err(NewsParseError::CatalogMalformedPayload { kind: KIND });
    }

    let content_html = decode_html_entities_only(&raw_content).unwrap_or(raw_content.clone());
    let content_text = strip_html_for_translation(&content_html);

    let xxid = news_opt_str(container, &["xxid", "id"])
        .unwrap_or_else(|| fallback_xxid.trim().to_owned());

    Ok(NewsTranslation {
        xxid,
        title,
        content_html,
        content_text,
        source_language: news_opt_str(container, &["sourceLang", "srcLang", "from", "sourceLanguage"]),
        target_language: news_opt_str(container, &["targetLang", "tgtLang", "to", "targetLanguage"]),
    })
}

/// Parses department filter options from [`NEWS_DEPARTMENTS_PATH`].
pub fn parse_news_departments(body: &str) -> Result<Vec<NewsDepartmentOption>, NewsParseError> {
    const KIND: &str = "news_departments";
    let root = parse_news_json_envelope(body, KIND)?;
    let arr = extract_news_array(
        &root,
        &["dwList", "dataList", "list", "rows", "resultsList", "items"],
    )
    .ok_or(NewsParseError::CatalogMalformedPayload { kind: KIND })?;

    let mut out = Vec::with_capacity(arr.len());
    for entry in arr {
        let obj = entry
            .as_object()
            .ok_or(NewsParseError::CatalogMalformedPayload { kind: KIND })?;
        let id = news_opt_str(obj, &["dwnm", "fbdwnm", "dwh", "id", "code", "dm"])
            .ok_or(NewsParseError::CatalogMalformedPayload { kind: KIND })?;
        let name = news_opt_str(obj, &["dwmc", "fbdwmc", "mc", "name", "lydw", "label"])
            .unwrap_or_else(|| id.clone());
        let count = news_opt_u64(obj, &["count", "num", "total", "xxCount"]);
        out.push(NewsDepartmentOption { id, name, count });
    }
    Ok(out)
}

/// Parses subcategory filter options from [`NEWS_SUBCATEGORIES_PATH`].
pub fn parse_news_subcategories(body: &str) -> Result<Vec<NewsSubcategoryOption>, NewsParseError> {
    const KIND: &str = "news_subcategories";
    let root = parse_news_json_envelope(body, KIND)?;
    let arr = extract_news_array(
        &root,
        &["lmflList", "flList", "dataList", "list", "rows", "resultsList"],
    )
    .ok_or(NewsParseError::CatalogMalformedPayload { kind: KIND })?;

    let mut out = Vec::with_capacity(arr.len());
    for entry in arr {
        let obj = entry
            .as_object()
            .ok_or(NewsParseError::CatalogMalformedPayload { kind: KIND })?;
        let id = news_opt_str(obj, &["flid", "lmflid", "id", "code", "lmid", "dm"])
            .ok_or(NewsParseError::CatalogMalformedPayload { kind: KIND })?;
        let name = news_opt_str(obj, &["flmc", "lmflmc", "lmmc", "mc", "name", "label"])
            .unwrap_or_else(|| id.clone());
        let parent_id = news_opt_str(obj, &["lmid", "flmid", "parentId", "pid"]);
        out.push(NewsSubcategoryOption {
            id,
            name,
            parent_id,
        });
    }
    Ok(out)
}

/// Parses banner/carousel items from [`NEWS_BANNER_PATH`].
pub fn parse_news_banner(body: &str) -> Result<Vec<NewsBannerItem>, NewsParseError> {
    const KIND: &str = "news_banner";
    let root = parse_news_json_envelope(body, KIND)?;
    let arr = extract_news_array(
        &root,
        &["bannerList", "dataList", "list", "rows", "resultsList", "items"],
    )
    .ok_or(NewsParseError::CatalogMalformedPayload { kind: KIND })?;

    let mut out = Vec::with_capacity(arr.len());
    for (idx, entry) in arr.iter().enumerate() {
        let obj = entry
            .as_object()
            .ok_or(NewsParseError::CatalogMalformedPayload { kind: KIND })?;
        let id = news_opt_str(obj, &["id", "bannerId", "xxid", "tpid", "tpId"])
            .unwrap_or_else(|| format!("banner-{idx}"));
        let title = news_opt_str(obj, &["bt", "title", "mc", "name", "alt"]).unwrap_or_default();
        let image_url = news_opt_str(
            obj,
            &["tplj", "imgUrl", "imageUrl", "picUrl", "tpdz", "imgPath", "wjid"],
        );
        let link_url = news_opt_str(
            obj,
            &["ljdz", "linkUrl", "href", "jumpUrl", "tzdz", "xxlj", "url"],
        );
        let sort_order = news_opt_i64(obj, &["px", "sort", "orderNum", "xh"]);
        out.push(NewsBannerItem {
            id,
            title,
            image_url,
            link_url,
            sort_order,
        });
    }
    Ok(out)
}

/// Parses recent news items from [`NEWS_RECENT_MORE_PATH`].
pub fn parse_recent_news(body: &str) -> Result<NewsPage, NewsParseError> {
    const KIND: &str = "recent_news";
    let root = parse_news_json_envelope(body, KIND)?;
    let arr = extract_news_array(
        &root,
        &["resultsList", "dataList", "list", "rows", "items"],
    )
    .ok_or(NewsParseError::CatalogMalformedPayload { kind: KIND })?;

    let mut items = Vec::with_capacity(arr.len());
    for (index, entry) in arr.iter().enumerate() {
        let normalized_entry;
        let target = if let Some(obj) = entry.as_object() {
            if !obj.contains_key("url")
                || !obj.contains_key("time")
                || !obj.contains_key("dwmc_show")
                || !obj.contains_key("yxzd")
                || !obj.contains_key("sfsc")
            {
                let mut map = obj.clone();
                if !map.contains_key("url") {
                    if let Some(v) = map.get("xxlj").or_else(|| map.get("linkUrl")).cloned() {
                        map.insert("url".to_owned(), v);
                    }
                }
                if !map.contains_key("time") {
                    if let Some(v) = map.get("fbsj").or_else(|| map.get("publishTime")).cloned() {
                        map.insert("time".to_owned(), v);
                    }
                }
                if !map.contains_key("dwmc_show") {
                    if let Some(v) = map.get("fbdw").or_else(|| map.get("dwmc")).or_else(|| map.get("source")).cloned() {
                        map.insert("dwmc_show".to_owned(), v);
                    }
                }
                if !map.contains_key("yxzd") {
                    let v = map.get("sfzd").cloned().unwrap_or_else(|| Value::String("0".to_owned()));
                    map.insert("yxzd".to_owned(), v);
                }
                if !map.contains_key("sfsc") {
                    map.insert("sfsc".to_owned(), Value::Bool(false));
                }
                normalized_entry = Value::Object(map);
                &normalized_entry
            } else {
                entry
            }
        } else {
            entry
        };
        items.push(parse_news_item(target, index, NewsFeedKind::Search).map_err(malformed)?);
    }
    Ok(NewsPage {
        feed: NewsFeedKind::Search,
        items,
    })
}

fn push_news_media_entry(
    out: &mut Vec<NewsMediaItem>,
    fallback_xxid: Option<&str>,
    entry: &Value,
) -> Result<(), NewsParseError> {
    const KIND: &str = "news_media";
    let obj = entry
        .as_object()
        .ok_or(NewsParseError::CatalogMalformedPayload { kind: KIND })?;
    let xxid = news_opt_str(obj, &["xxid", "xnzxId", "xnzxid", "ywId", "id"])
        .or_else(|| fallback_xxid.map(str::to_owned))
        .unwrap_or_default();
    let url = news_opt_str(
        obj,
        &["url", "wjlj", "tplj", "videoUrl", "imgUrl", "src", "path", "fileUrl"],
    )
    .ok_or(NewsParseError::CatalogMalformedPayload { kind: KIND })?;
    let media_type = news_opt_str(obj, &["mediaType", "type", "wjlx", "lx"]).unwrap_or_else(|| {
        let lower = url.to_ascii_lowercase();
        if lower.ends_with(".mp4") || lower.ends_with(".m3u8") || lower.contains("video") {
            "video".to_owned()
        } else {
            "image".to_owned()
        }
    });
    let cover_url = news_opt_str(obj, &["coverUrl", "fmtp", "poster", "thumbUrl", "slt"]);
    let title = news_opt_str(obj, &["bt", "title", "wjmc", "name"]);
    out.push(NewsMediaItem {
        xxid,
        media_type,
        url,
        cover_url,
        title,
    });
    Ok(())
}

/// Parses batch news image/video media metadata from [`NEWS_MEDIA_PATH`].
pub fn parse_news_media(body: &str) -> Result<Vec<NewsMediaItem>, NewsParseError> {
    const KIND: &str = "news_media";
    let root = parse_news_json_envelope(body, KIND)?;
    let mut out = Vec::new();

    if let Some(arr) = extract_news_array(
        &root,
        &["mediaList", "dataList", "list", "rows", "resultsList", "files"],
    ) {
        for entry in arr {
            push_news_media_entry(&mut out, None, entry)?;
        }
        return Ok(out);
    }

    // Also support map-shaped `object`: { "<xxid>": [ { ... } ] | { ... } }
    let container = root
        .as_object()
        .and_then(|obj| obj.get("object").or_else(|| obj.get("data")))
        .and_then(Value::as_object)
        .ok_or(NewsParseError::CatalogMalformedPayload { kind: KIND })?;

    for (key, value) in container {
        match value {
            Value::Array(items) => {
                for entry in items {
                    push_news_media_entry(&mut out, Some(key), entry)?;
                }
            }
            Value::Object(_) => {
                push_news_media_entry(&mut out, Some(key), value)?;
            }
            Value::String(url) if !url.trim().is_empty() => {
                out.push(NewsMediaItem {
                    xxid: key.clone(),
                    media_type: "image".to_owned(),
                    url: url.trim().to_owned(),
                    cover_url: None,
                    title: None,
                });
            }
            Value::Null => {}
            _ => return Err(NewsParseError::CatalogMalformedPayload { kind: KIND }),
        }
    }
    Ok(out)
}

/// Translates a news article via `/b/info/common/translate/aiTranslate?xxid={xxid}`.
pub async fn ai_translate_news(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    xxid: &str,
) -> Result<NewsTranslation, NewsParseError> {
    let xxid = validate_news_query_token("xxid", xxid)?;
    let body = match session
        .get_portal_page(coordinator, NEWS_AI_TRANSLATE_PATH, &[("xxid", xxid.as_str())])
        .await
    {
        Ok(body) => body,
        Err(_) => session
            .post_portal_form(
                coordinator,
                NEWS_AI_TRANSLATE_PATH,
                &[],
                &[("xxid", xxid.as_str())],
            )
            .await
            .map_err(|err| NewsParseError::Session {
                message: err.to_string(),
            })?,
    };
    parse_news_translation(&body, &xxid)
}

/// Fetches department filter options for a news column via
/// `/b/info/xxfb_fg/xnzx/lm/getDwlistByLmid?lmid={lmid}`.
pub async fn fetch_news_departments(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    lmid: &str,
) -> Result<Vec<NewsDepartmentOption>, NewsParseError> {
    let lmid = validate_news_query_token("lmid", lmid)?;
    let body = session
        .get_portal_page(coordinator, NEWS_DEPARTMENTS_PATH, &[("lmid", lmid.as_str())])
        .await
        .map_err(|err| NewsParseError::Session {
            message: err.to_string(),
        })?;
    parse_news_departments(&body)
}

/// Fetches subcategory filter options for a news column via
/// `/b/info/xxfb_fg/xnzx/lm/getLmflListByLmid?lmid={lmid}`.
pub async fn fetch_news_subcategories(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    lmid: &str,
) -> Result<Vec<NewsSubcategoryOption>, NewsParseError> {
    let lmid = validate_news_query_token("lmid", lmid)?;
    let body = session
        .get_portal_page(
            coordinator,
            NEWS_SUBCATEGORIES_PATH,
            &[("lmid", lmid.as_str())],
        )
        .await
        .map_err(|err| NewsParseError::Session {
            message: err.to_string(),
        })?;
    parse_news_subcategories(&body)
}

/// Fetches banner/carousel items for a news column via
/// `/b/info/xxfb_fg/xnzx/getTBanner?lmid={lmid}` (defaults to `LM_JS_SY_DH`).
pub async fn fetch_news_banner(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    lmid: Option<&str>,
) -> Result<Vec<NewsBannerItem>, NewsParseError> {
    let resolved_lmid = match lmid.map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => validate_news_query_token("lmid", raw)?,
        None => DEFAULT_NEWS_BANNER_LMID.to_owned(),
    };
    let body = session
        .get_portal_page(
            coordinator,
            NEWS_BANNER_PATH,
            &[("lmid", resolved_lmid.as_str())],
        )
        .await
        .map_err(|err| NewsParseError::Session {
            message: err.to_string(),
        })?;
    parse_news_banner(&body)
}

/// Fetches paginated recent news items via
/// `/b/xnzx/search/info/xxfb_fg/teacher/getRecentlyInfo/more?oType={o_type}`.
pub async fn fetch_recent_news(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    o_type: &str,
    page: u32,
    page_size: u32,
) -> Result<NewsPage, NewsParseError> {
    let o_type = validate_news_query_token("oType", o_type)?;
    if page == 0 {
        return Err(NewsParseError::InvalidInput {
            field: "page",
            reason: "page must be >= 1".to_owned(),
        });
    }
    if page_size == 0 || page_size > DEFAULT_MAX_PAGE_SIZE {
        return Err(NewsParseError::InvalidInput {
            field: "page_size",
            reason: format!("page_size must be between 1 and {DEFAULT_MAX_PAGE_SIZE}"),
        });
    }
    let page_str = page.to_string();
    let size_str = page_size.to_string();
    let body = session
        .post_portal_form(
            coordinator,
            NEWS_RECENT_MORE_PATH,
            &[
                (DEFAULT_LIST_PAGE_FIELD, page_str.as_str()),
                (DEFAULT_LIST_PAGE_SIZE_FIELD, size_str.as_str()),
            ],
            &[(DEFAULT_LIST_OPERATION_FIELD, o_type.as_str())],
        )
        .await
        .map_err(|err| NewsParseError::Session {
            message: err.to_string(),
        })?;
    parse_recent_news(&body)
}

/// Fetches image/video media metadata for one or more news IDs via
/// `/b/xnzx/search/info/xxfb_fg/common/getXnzxImageOrVideo?xnzxIds={csv}`.
pub async fn fetch_news_media(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    xxids: &[&str],
) -> Result<Vec<NewsMediaItem>, NewsParseError> {
    if xxids.is_empty() {
        return Err(NewsParseError::InvalidInput {
            field: "xxids",
            reason: "must provide at least one xxid".to_owned(),
        });
    }
    let mut cleaned = Vec::with_capacity(xxids.len());
    for raw in xxids {
        cleaned.push(validate_news_query_token("xxid", raw)?);
    }
    let csv = cleaned.join(",");
    let body = session
        .get_portal_page(coordinator, NEWS_MEDIA_PATH, &[("xnzxIds", csv.as_str())])
        .await
        .map_err(|err| NewsParseError::Session {
            message: err.to_string(),
        })?;
    parse_news_media(&body)
}

/// Strips `<think>...</think>` reasoning tags emitted by streaming LLM endpoints.
fn strip_think_blocks(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(start) = rest.find("<think>") {
        out.push_str(&rest[..start]);
        let after_open = &rest[start + "<think>".len()..];
        if let Some(end) = after_open.find("</think>") {
            rest = &after_open[end + "</think>".len()..];
        } else {
            rest = "";
            break;
        }
    }
    out.push_str(rest);
    out.trim().to_owned()
}

/// Parses an SSE stream (or JSON fallback) returned by [`NEWS_AI_TRANSLATE_STREAM_PATH`].
pub fn parse_news_ai_translate_stream(
    raw: &str,
    fallback_xxid: &str,
) -> Result<NewsTranslation, NewsParseError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(NewsParseError::MalformedJson {
            message: "AI translation stream response body is empty".to_owned(),
        });
    }
    if trimmed.starts_with('{') {
        if let Ok(parsed) = parse_news_translation(trimmed, fallback_xxid) {
            return Ok(parsed);
        }
    }

    let mut title_chunks = String::new();
    let mut content_chunks = String::new();
    let mut saw_sse_data = false;

    for line in trimmed.lines() {
        let line = line.trim();
        let Some(data) = line.strip_prefix("data:") else {
            continue;
        };
        let payload = data.trim();
        if payload.is_empty() || payload == "[DONE]" {
            continue;
        }
        saw_sse_data = true;
        if let Ok(json) = serde_json::from_str::<Value>(payload) {
            if let Some(obj) = json.as_object() {
                if let Some(t) = obj
                    .get("title")
                    .or_else(|| obj.get("bt"))
                    .and_then(Value::as_str)
                {
                    title_chunks.push_str(t);
                }
                if let Some(c) = obj
                    .get("content")
                    .or_else(|| obj.get("nr"))
                    .or_else(|| obj.get("text"))
                    .or_else(|| obj.get("delta"))
                    .or_else(|| obj.get("data"))
                    .and_then(Value::as_str)
                {
                    content_chunks.push_str(c);
                } else if let Some(choices) = obj.get("choices").and_then(Value::as_array) {
                    for choice in choices {
                        if let Some(delta) = choice
                            .get("delta")
                            .and_then(|d| d.get("content"))
                            .and_then(Value::as_str)
                        {
                            content_chunks.push_str(delta);
                        }
                    }
                }
            } else if let Some(s) = json.as_str() {
                content_chunks.push_str(s);
            }
        } else {
            content_chunks.push_str(payload);
        }
    }

    let cleaned_content = if saw_sse_data {
        strip_think_blocks(&content_chunks)
    } else {
        strip_think_blocks(trimmed)
    };
    let cleaned_title = strip_think_blocks(&title_chunks);
    if cleaned_content.is_empty() && cleaned_title.is_empty() {
        return Err(NewsParseError::MalformedJson {
            message: "AI translation stream returned empty content".to_owned(),
        });
    }
    let content_text = strip_html_for_translation(&cleaned_content);
    let title = if cleaned_title.is_empty() {
        content_text
            .lines()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("")
            .trim()
            .to_owned()
    } else {
        cleaned_title
    };
    Ok(NewsTranslation {
        xxid: fallback_xxid.trim().to_owned(),
        title,
        content_html: cleaned_content,
        content_text,
        source_language: Some("zh".to_owned()),
        target_language: Some("en".to_owned()),
    })
}

/// Calls the live streaming AI translation endpoint [`NEWS_AI_TRANSLATE_STREAM_PATH`]
/// and falls back to [`ai_translate_news`] if the stream fails or returns empty content.
pub async fn ai_translate_news_stream(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    xxid: &str,
) -> Result<NewsTranslation, NewsParseError> {
    let cleaned = validate_news_query_token("xxid", xxid)?;
    let stream_res = session
        .post_portal_form(
            coordinator,
            NEWS_AI_TRANSLATE_STREAM_PATH,
            &[("xxid", cleaned.as_str())],
            &[("xxid", cleaned.as_str())],
        )
        .await;
    if let Ok(body) = stream_res {
        if let Ok(parsed) = parse_news_ai_translate_stream(&body, &cleaned) {
            return Ok(parsed);
        }
    }
    ai_translate_news(session, coordinator, &cleaned).await
}

/// Fetches child subcategories for a parent subcategory via
/// `/b/info/xxfb_common/teacher/lmxxflb/getChild?pxxflid={parent_id}`.
pub async fn fetch_news_subcategory_children(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    parent_id: &str,
) -> Result<Vec<NewsSubcategoryOption>, NewsParseError> {
    let cleaned = validate_news_query_token("parent_id", parent_id)?;
    let body = session
        .post_portal_form(
            coordinator,
            NEWS_SUBCATEGORY_CHILDREN_PATH,
            &[("pxxflid", cleaned.as_str())],
            &[("pxxflid", cleaned.as_str())],
        )
        .await
        .map_err(|err| NewsParseError::Session {
            message: err.to_string(),
        })?;
    parse_news_subcategories(&body)
}

/// Parses a batch `{xxid: bool}` or `[{xxid, flag}]` response from focus/top status endpoints.
pub fn parse_news_status_map(body: &str) -> Result<Vec<(String, bool)>, NewsParseError> {
    let root: Value = serde_json::from_str(body.trim()).map_err(|err| NewsParseError::MalformedJson {
        message: err.to_string(),
    })?;
    let payload = root
        .get("object")
        .or_else(|| root.get("data"))
        .unwrap_or(&root);
    let mut out = Vec::new();
    match payload {
        Value::Object(map) => {
            for (k, v) in map {
                let flag = if let Some(b) = v.as_bool() {
                    b
                } else if let Some(n) = v.as_i64() {
                    n != 0
                } else if let Some(s) = v.as_str() {
                    matches!(s.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "y")
                } else {
                    false
                };
                out.push((k.clone(), flag));
            }
        }
        Value::Array(items) => {
            for item in items {
                if let Some(obj) = item.as_object() {
                    let id = obj
                        .get("xxid")
                        .or_else(|| obj.get("xnzxId"))
                        .or_else(|| obj.get("id"))
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .trim();
                    if id.is_empty() {
                        continue;
                    }
                    let val = obj
                        .get("isFocus")
                        .or_else(|| obj.get("isTop"))
                        .or_else(|| obj.get("sfzd"))
                        .or_else(|| obj.get("sfsc"))
                        .or_else(|| obj.get("flag"));
                    let flag = if let Some(b) = val.and_then(Value::as_bool) {
                        b
                    } else if let Some(n) = val.and_then(Value::as_i64) {
                        n != 0
                    } else if let Some(s) = val.and_then(Value::as_str) {
                        matches!(s.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "y")
                    } else {
                        false
                    };
                    out.push((id.to_owned(), flag));
                }
            }
        }
        _ => {}
    }
    Ok(out)
}

/// Fetches batch focus/favorite status for news IDs via [`NEWS_FOCUS_STATUS_PATH`].
pub async fn fetch_news_focus_status(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    xxids: &[&str],
) -> Result<Vec<(String, bool)>, NewsParseError> {
    if xxids.is_empty() {
        return Ok(Vec::new());
    }
    let mut cleaned = Vec::with_capacity(xxids.len());
    for raw in xxids {
        cleaned.push(validate_news_query_token("xxid", raw)?);
    }
    let csv = cleaned.join(",");
    let body = session
        .post_portal_form(
            coordinator,
            NEWS_FOCUS_STATUS_PATH,
            &[("xnzxIds", csv.as_str())],
            &[("xnzxIds", csv.as_str())],
        )
        .await
        .map_err(|err| NewsParseError::Session {
            message: err.to_string(),
        })?;
    parse_news_status_map(&body)
}

/// Fetches batch pinned/top status for news IDs via [`NEWS_TOP_STATUS_PATH`].
pub async fn fetch_news_top_status(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    xxids: &[&str],
) -> Result<Vec<(String, bool)>, NewsParseError> {
    if xxids.is_empty() {
        return Ok(Vec::new());
    }
    let mut cleaned = Vec::with_capacity(xxids.len());
    for raw in xxids {
        cleaned.push(validate_news_query_token("xxid", raw)?);
    }
    let csv = cleaned.join(",");
    let body = session
        .post_portal_form(
            coordinator,
            NEWS_TOP_STATUS_PATH,
            &[("xnzxIds", csv.as_str())],
            &[("xnzxIds", csv.as_str())],
        )
        .await
        .map_err(|err| NewsParseError::Session {
            message: err.to_string(),
        })?;
    parse_news_status_map(&body)
}

/// Parses batch news text summaries returned by [`NEWS_SUMMARIES_PATH`].
pub fn parse_news_summaries(body: &str) -> Result<Vec<(String, String)>, NewsParseError> {
    let root: Value = serde_json::from_str(body.trim()).map_err(|err| NewsParseError::MalformedJson {
        message: err.to_string(),
    })?;
    let payload = root
        .get("object")
        .or_else(|| root.get("data"))
        .unwrap_or(&root);
    let mut out = Vec::new();
    match payload {
        Value::Object(map) => {
            for (k, v) in map {
                if let Some(s) = v.as_str() {
                    out.push((k.clone(), strip_html_for_translation(s)));
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                if let Some(obj) = item.as_object() {
                    let id = obj
                        .get("xxid")
                        .or_else(|| obj.get("xnzxId"))
                        .or_else(|| obj.get("id"))
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .trim();
                    let text = obj
                        .get("nr")
                        .or_else(|| obj.get("zy"))
                        .or_else(|| obj.get("summary"))
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    if !id.is_empty() {
                        out.push((id.to_owned(), strip_html_for_translation(text)));
                    }
                }
            }
        }
        _ => {}
    }
    Ok(out)
}

/// Fetches batch text summaries for news IDs via [`NEWS_SUMMARIES_PATH`].
pub async fn fetch_news_summaries(
    session: &InfoSessionAdapter,
    coordinator: &SessionCoordinator,
    xxids: &[&str],
) -> Result<Vec<(String, String)>, NewsParseError> {
    if xxids.is_empty() {
        return Ok(Vec::new());
    }
    let mut cleaned = Vec::with_capacity(xxids.len());
    for raw in xxids {
        cleaned.push(validate_news_query_token("xxid", raw)?);
    }
    let csv = cleaned.join(",");
    let body = session
        .post_portal_form(
            coordinator,
            NEWS_SUMMARIES_PATH,
            &[("xnzxIds", csv.as_str())],
            &[("xnzxIds", csv.as_str())],
        )
        .await
        .map_err(|err| NewsParseError::Session {
            message: err.to_string(),
        })?;
    parse_news_summaries(&body)
}

#[cfg(test)]
mod extended_news_tests {
    use super::*;

    #[test]
    fn parses_news_ai_translate_stream_and_strips_think() {
        let sse = "data: {\"delta\":\"<think>internal reasoning</think>\"}\n\
data: {\"title\":\"Spring Notice\",\"delta\":\"Registration opens Monday.\"}\n\
data: [DONE]\n";
        let parsed = parse_news_ai_translate_stream(sse, "XX-42").expect("stream");
        assert_eq!(parsed.xxid, "XX-42");
        assert_eq!(parsed.title, "Spring Notice");
        assert_eq!(parsed.content_text, "Registration opens Monday.");
        assert!(!parsed.content_text.contains("internal reasoning"));
    }

    #[test]
    fn parses_news_status_map_and_summaries() {
        let status_json = r#"{"result":"success","object":{"XX-1":"1","XX-2":0,"XX-3":true}}"#;
        let map = parse_news_status_map(status_json).expect("status map");
        assert_eq!(map.len(), 3);
        assert!(map.iter().any(|(k, v)| k == "XX-1" && *v));
        assert!(map.iter().any(|(k, v)| k == "XX-2" && !*v));
        assert!(map.iter().any(|(k, v)| k == "XX-3" && *v));

        let sum_json = r#"{"result":"success","object":{"XX-1":"<p>Hello <b>world</b></p>"}}"#;
        let sums = parse_news_summaries(sum_json).expect("summaries");
        assert_eq!(sums, vec![("XX-1".to_owned(), "Hello world".to_owned())]);
    }

    #[test]
    fn parses_news_translation_payload() {
        let body = r#"{
            "result": "success",
            "object": {
                "xxid": "XX-1001",
                "bt": "Notice on Spring Semester Registration",
                "nr": "<p>Registration opens <strong>Monday</strong>.</p>",
                "sourceLang": "zh",
                "targetLang": "en"
            }
        }"#;
        let parsed = parse_news_translation(body, "FALLBACK").expect("translation");
        assert_eq!(parsed.xxid, "XX-1001");
        assert_eq!(parsed.title, "Notice on Spring Semester Registration");
        assert!(parsed.content_html.contains("<strong>Monday</strong>"));
        assert_eq!(parsed.content_text, "Registration opens Monday.");
        assert_eq!(parsed.source_language.as_deref(), Some("zh"));
        assert_eq!(parsed.target_language.as_deref(), Some("en"));
    }

    #[test]
    fn parses_news_departments_and_subcategories() {
        let dept_body = r#"{
            "result": "success",
            "object": [
                {"dwnm": "001", "dwmc": "教务处", "count": 42},
                {"dwnm": "002", "dwmc": "研究生院"}
            ]
        }"#;
        let depts = parse_news_departments(dept_body).expect("departments");
        assert_eq!(depts.len(), 2);
        assert_eq!(depts[0].id, "001");
        assert_eq!(depts[0].name, "教务处");
        assert_eq!(depts[0].count, Some(42));
        assert_eq!(depts[1].count, None);

        let sub_body = r#"{
            "result": "success",
            "object": [
                {"flid": "FL01", "flmc": "本科教学", "lmid": "LM_BG"},
                {"flid": "FL02", "flmc": "学籍管理", "lmid": "LM_BG"}
            ]
        }"#;
        let subs = parse_news_subcategories(sub_body).expect("subcategories");
        assert_eq!(subs.len(), 2);
        assert_eq!(subs[0].id, "FL01");
        assert_eq!(subs[0].name, "本科教学");
        assert_eq!(subs[0].parent_id.as_deref(), Some("LM_BG"));
    }

    #[test]
    fn parses_news_banner_items() {
        let body = r#"{
            "result": "success",
            "object": [
                {
                    "id": "BN-1",
                    "bt": "Campus Spring Festival",
                    "tplj": "/upload/banner1.jpg",
                    "ljdz": "/f/info/xxfb_fg/xnzx/template/detail?xxid=123",
                    "px": 1
                }
            ]
        }"#;
        let banners = parse_news_banner(body).expect("banners");
        assert_eq!(banners.len(), 1);
        assert_eq!(banners[0].id, "BN-1");
        assert_eq!(banners[0].title, "Campus Spring Festival");
        assert_eq!(banners[0].image_url.as_deref(), Some("/upload/banner1.jpg"));
        assert_eq!(banners[0].sort_order, Some(1));
    }

    #[test]
    fn parses_recent_news_page() {
        let body = r#"{
            "result": "success",
            "object": {
                "resultsList": [
                    {
                        "xxid": "REC-01",
                        "bt": "Recent Campus Update",
                        "xxlj": "/f/info/xxfb_fg/xnzx/template/detail?xxid=REC-01",
                        "fbsj": "2026-03-01",
                        "fbdw": "校长办公室",
                        "sfzd": "0",
                        "lmid": "LM_BG",
                        "sfsc": false
                    }
                ]
            }
        }"#;
        let page = parse_recent_news(body).expect("recent news");
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].id, "REC-01");
        assert_eq!(page.items[0].title, "Recent Campus Update");
    }

    #[test]
    fn parses_news_media_array_and_map_shapes() {
        let array_body = r#"{
            "result": "success",
            "object": [
                {"xxid": "XX-1", "mediaType": "image", "url": "/img/a.jpg", "title": "Photo A"},
                {"xxid": "XX-2", "url": "/video/b.mp4", "coverUrl": "/img/b.jpg"}
            ]
        }"#;
        let items = parse_news_media(array_body).expect("media array");
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].media_type, "image");
        assert_eq!(items[1].media_type, "video");
        assert_eq!(items[1].cover_url.as_deref(), Some("/img/b.jpg"));

        let map_body = r#"{
            "result": "success",
            "object": {
                "XX-9": [{"url": "/img/9.png"}]
            }
        }"#;
        let mapped = parse_news_media(map_body).expect("media map");
        assert_eq!(mapped.len(), 1);
        assert_eq!(mapped[0].xxid, "XX-9");
        assert_eq!(mapped[0].url, "/img/9.png");
    }

    #[test]
    fn rejects_login_html_on_extended_news_parsers() {
        let login_html = "<html><title>清华大学统一身份认证</title><form><input name='i_user'><input name='i_pass'></form></html>";
        assert_eq!(
            parse_news_departments(login_html).unwrap_err(),
            NewsParseError::HtmlLoginPage
        );
        assert_eq!(
            parse_news_translation(login_html, "1").unwrap_err(),
            NewsParseError::HtmlLoginPage
        );
    }
}
