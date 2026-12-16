//! Read-only adapters and parsers for auxiliary Tsinghua campus information portals:
//! - Off-campus e-resources navigation (`http://tlink.lib.tsinghua.edu.cn/dbs-navigation`)
//! - Campus regulations search index (`https://gzzdjs.tsinghua.edu.cn/index.html`)
//! - Teaching building study rooms overview (`https://jxlytj.tsinghua.edu.cn/`)
//! - Archive destination query overview (`http://dagdzkf.tsinghua.edu.cn/`)

use scraper::{Html, Selector};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use reqwest::Url;

use crate::transport::{CampusHttpTransport, TransportError};

/// Off-campus library e-resources navigation page (`tlink.lib.tsinghua.edu.cn`).
pub const OFF_CAMPUS_ERESOURCES_URL: &str = "https://tlink.lib.tsinghua.edu.cn/dbs-navigation";

/// Tsinghua University regulations search portal (`gzzdjs.tsinghua.edu.cn`).
pub const REGULATIONS_INDEX_URL: &str = "https://gzzdjs.tsinghua.edu.cn/index.html";

/// Teaching building study room reservation portal (`jxlytj.tsinghua.edu.cn`).
pub const TEACHING_BUILDING_ROOMS_URL: &str = "https://jxlytj.tsinghua.edu.cn/";

/// Personnel archive forwarding destination query portal (`dagdzkf.tsinghua.edu.cn`).
pub const ARCHIVE_DESTINATION_URL: &str = "http://dagdzkf.tsinghua.edu.cn/";

/// Errors produced by [`CampusExtrasAdapter`] and its parsers.
#[derive(Debug, Error)]
pub enum CampusExtrasError {
    #[error(transparent)]
    Transport(#[from] TransportError),
    #[error("failed to decode campus extras JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("failed to parse campus extras response: {0}")]
    Parse(String),
}

/// One electronic database / e-resource entry from the off-campus navigation portal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OffCampusEResourceItem {
    pub id: Option<String>,
    pub name: String,
    pub category: Option<String>,
    pub access_type: Option<String>,
    pub url: String,
    pub description: Option<String>,
}

/// Overview and navigation list for Tsinghua off-campus electronic resources.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OffCampusEResourcesOverview {
    pub page_title: String,
    pub source_url: String,
    pub login_url: Option<String>,
    pub search_placeholder: Option<String>,
    pub categories: Vec<String>,
    pub items: Vec<OffCampusEResourceItem>,
}

/// A regulation category or navigation entry from `gzzdjs.tsinghua.edu.cn`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegulationCategory {
    pub id: Option<String>,
    pub name: String,
    pub count: Option<u32>,
    pub url: Option<String>,
}

/// A regulation notice or announcement item from `gzzdjs.tsinghua.edu.cn`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegulationNotice {
    pub title: String,
    pub publish_date: Option<String>,
    pub category: Option<String>,
    pub url: Option<String>,
}

/// Index overview of the Tsinghua regulations search portal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegulationsIndex {
    pub page_title: String,
    pub source_url: String,
    pub requires_sso: bool,
    pub categories: Vec<RegulationCategory>,
    pub notices: Vec<RegulationNotice>,
}

/// Summary of study rooms in one teaching building (`jxlytj.tsinghua.edu.cn`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TeachingBuildingRoomSummary {
    pub building_id: Option<String>,
    pub building_name: String,
    pub room_count: Option<u32>,
    pub available_count: Option<u32>,
    pub open_hours: Option<String>,
    pub booking_url: Option<String>,
}

/// Overview of teaching building study rooms (`jxlytj.tsinghua.edu.cn`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TeachingBuildingRoomsOverview {
    pub page_title: String,
    pub source_url: String,
    pub requires_sso: bool,
    pub notices: Vec<String>,
    pub buildings: Vec<TeachingBuildingRoomSummary>,
}

/// A query input field displayed on the archive destination query page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArchiveQueryField {
    pub name: String,
    pub required: bool,
    pub input_type: String,
    pub placeholder: Option<String>,
}

/// Overview metadata of the personnel archive destination query page (`dagdzkf.tsinghua.edu.cn`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArchiveDestinationOverview {
    pub page_title: String,
    pub heading: String,
    pub subtitle: Option<String>,
    pub source_url: String,
    pub query_fields: Vec<ArchiveQueryField>,
    pub notices: Vec<String>,
    pub query_api_hint: Option<String>,
}

/// Read-only adapter for auxiliary Tsinghua campus portals.
#[derive(Clone)]
pub struct CampusExtrasAdapter {
    transport: CampusHttpTransport,
}

impl CampusExtrasAdapter {
    /// Creates an adapter backed by the provided [`CampusHttpTransport`].
    pub fn new(transport: CampusHttpTransport) -> Self {
        Self { transport }
    }

    /// Fetches the off-campus library e-resources navigation overview.
    pub async fn fetch_off_campus_eresources(
        &self,
    ) -> Result<OffCampusEResourcesOverview, CampusExtrasError> {
        self.fetch_off_campus_eresources_from(OFF_CAMPUS_ERESOURCES_URL)
            .await
    }

    /// Fetches the off-campus library e-resources navigation overview from a custom URL.
    pub async fn fetch_off_campus_eresources_from(
        &self,
        url: &str,
    ) -> Result<OffCampusEResourcesOverview, CampusExtrasError> {
        let body = self.transport.get_text(url).await?;
        let mut overview = parse_off_campus_eresources(&body, url)?;
        let trimmed = body.trim_start();
        if overview.items.is_empty()
            && !trimmed.starts_with('{')
            && !trimmed.starts_with('[')
            && url.contains("/dbs-navigation")
            && !url.contains(":sq")
        {
            let sq_url = format!("{}:sq", url.trim_end_matches('/'));
            let payload = serde_json::json!({
                "searchText": "",
                "pageNumber": 1,
                "facetsList": [],
                "pageSize": 1000,
                "sortOrder": "",
                "lettersQuery": ""
            });
            if let Ok(sq_body) = self.transport.post_json(&sq_url, &payload).await {
                if let Ok(sq_overview) = parse_off_campus_eresources(&sq_body, url) {
                    if !sq_overview.items.is_empty() {
                        overview.items = sq_overview.items;
                    }
                    if overview.categories.is_empty() && !sq_overview.categories.is_empty() {
                        overview.categories = sq_overview.categories;
                    }
                }
            }
        }
        Ok(overview)
    }

    /// Fetches the Tsinghua regulations search portal index (categories & notices).
    pub async fn fetch_regulations_index(&self) -> Result<RegulationsIndex, CampusExtrasError> {
        self.fetch_regulations_index_from(REGULATIONS_INDEX_URL)
            .await
    }

    /// Fetches the Tsinghua regulations search portal index from a custom URL.
    pub async fn fetch_regulations_index_from(
        &self,
        url: &str,
    ) -> Result<RegulationsIndex, CampusExtrasError> {
        let body = self.transport.get_text(url).await?;
        parse_regulations_index(&body, url)
    }

    /// Fetches the teaching building study rooms overview.
    pub async fn fetch_teaching_building_rooms_overview(
        &self,
    ) -> Result<TeachingBuildingRoomsOverview, CampusExtrasError> {
        self.fetch_teaching_building_rooms_overview_from(TEACHING_BUILDING_ROOMS_URL)
            .await
    }

    /// Fetches the teaching building study rooms overview from a custom URL.
    pub async fn fetch_teaching_building_rooms_overview_from(
        &self,
        url: &str,
    ) -> Result<TeachingBuildingRoomsOverview, CampusExtrasError> {
        let body = self.transport.get_text(url).await?;
        let overview = parse_teaching_building_rooms_overview(&body, url)?;
        if overview.buildings.is_empty() && !overview.requires_sso && looks_like_spa_shell(&body) {
            if let Ok(parsed_url) = reqwest::Url::parse(url) {
                if let Ok(api_url) = parsed_url.join("/site/api/site/scene/list") {
                    if let Ok(api_body) = self.transport.get_text(api_url.as_str()).await {
                        if let Ok(api_overview) =
                            parse_teaching_building_rooms_overview(&api_body, url)
                        {
                            if !api_overview.buildings.is_empty() {
                                return Ok(api_overview);
                            }
                        }
                    }
                }
            }
        }
        Ok(overview)
    }

    /// Fetches the personnel archive forwarding destination query page overview.
    pub async fn fetch_archive_destination_overview(
        &self,
    ) -> Result<ArchiveDestinationOverview, CampusExtrasError> {
        self.fetch_archive_destination_overview_from(ARCHIVE_DESTINATION_URL)
            .await
    }

    /// Fetches the personnel archive forwarding destination query page overview from a custom URL.
    pub async fn fetch_archive_destination_overview_from(
        &self,
        url: &str,
    ) -> Result<ArchiveDestinationOverview, CampusExtrasError> {
        let body = self.transport.get_text(url).await?;
        parse_archive_destination_overview(&body, url)
    }
}

/// Convenience helper: fetches off-campus e-resources navigation using `transport`.
pub async fn fetch_off_campus_eresources(
    transport: &CampusHttpTransport,
) -> Result<OffCampusEResourcesOverview, CampusExtrasError> {
    CampusExtrasAdapter::new(transport.clone())
        .fetch_off_campus_eresources()
        .await
}

/// Convenience helper: fetches regulations search index using `transport`.
pub async fn fetch_regulations_index(
    transport: &CampusHttpTransport,
) -> Result<RegulationsIndex, CampusExtrasError> {
    CampusExtrasAdapter::new(transport.clone())
        .fetch_regulations_index()
        .await
}

/// Convenience helper: fetches teaching building study rooms overview using `transport`.
pub async fn fetch_teaching_building_rooms_overview(
    transport: &CampusHttpTransport,
) -> Result<TeachingBuildingRoomsOverview, CampusExtrasError> {
    CampusExtrasAdapter::new(transport.clone())
        .fetch_teaching_building_rooms_overview()
        .await
}

/// Convenience helper: fetches archive destination query overview using `transport`.
pub async fn fetch_archive_destination_overview(
    transport: &CampusHttpTransport,
) -> Result<ArchiveDestinationOverview, CampusExtrasError> {
    CampusExtrasAdapter::new(transport.clone())
        .fetch_archive_destination_overview()
        .await
}

#[derive(Debug, Deserialize)]
struct RawEResourceItemJson {
    #[serde(default, alias = "tableEntityId", alias = "dbId")]
    id: Option<String>,
    #[serde(default, alias = "title", alias = "dbName", alias = "resourceName")]
    name: String,
    #[serde(default, alias = "subject", alias = "typeName")]
    category: Option<String>,
    #[serde(default, alias = "accessMode", alias = "proxyType")]
    access_type: Option<String>,
    #[serde(default, alias = "serviceUrl", alias = "href")]
    url: String,
    #[serde(default, alias = "summary", alias = "intro")]
    description: Option<String>,
}

#[derive(Debug, Deserialize)]
struct RawEResourcesEnvelopeJson {
    #[serde(default)]
    page_title: Option<String>,
    #[serde(default)]
    categories: Vec<String>,
    #[serde(default, alias = "records", alias = "data", alias = "list")]
    items: Vec<RawEResourceItemJson>,
}

/// Parses HTML or JSON returned by `http://tlink.lib.tsinghua.edu.cn/dbs-navigation`.
pub fn parse_off_campus_eresources(
    body: &str,
    source_url: &str,
) -> Result<OffCampusEResourcesOverview, CampusExtrasError> {
    let trimmed = body.trim();
    if trimmed.is_empty() {
        return Err(CampusExtrasError::Parse(
            "empty response from off-campus e-resources portal".to_owned(),
        ));
    }

    if trimmed.starts_with('{') {
        if let Ok(root) = serde_json::from_str::<serde_json::Value>(trimmed) {
            if let Some(search_en) = root.get("searchEn").and_then(serde_json::Value::as_object) {
                let mut categories = Vec::new();
                if let Some(facets) = search_en
                    .get("facetsList")
                    .and_then(serde_json::Value::as_array)
                {
                    for facet in facets {
                        if let Some(vals) = facet
                            .get("facetsValueList")
                            .and_then(serde_json::Value::as_array)
                        {
                            for v in vals {
                                if let Some(label) = v
                                    .get("label")
                                    .and_then(serde_json::Value::as_str)
                                    .map(normalize_whitespace)
                                    .filter(|s| !s.is_empty())
                                {
                                    if !categories.contains(&label) {
                                        categories.push(label);
                                    }
                                }
                            }
                        }
                    }
                }
                let mut items = Vec::new();
                if let Some(results) = search_en
                    .get("results")
                    .and_then(serde_json::Value::as_array)
                {
                    for entry in results {
                        let Some(obj) = entry.as_object() else {
                            continue;
                        };
                        let name = obj
                            .get("title")
                            .and_then(serde_json::Value::as_str)
                            .map(normalize_whitespace)
                            .unwrap_or_default();
                        if name.is_empty() {
                            continue;
                        }
                        let id = obj
                            .get("tableEntityId")
                            .and_then(|v| match v {
                                serde_json::Value::Number(n) => Some(n.to_string()),
                                serde_json::Value::String(s) if !s.trim().is_empty() => {
                                    Some(s.trim().to_owned())
                                }
                                _ => None,
                            })
                            .or_else(|| {
                                obj.get("solrEntityId")
                                    .and_then(serde_json::Value::as_str)
                                    .map(|s| s.trim().to_owned())
                                    .filter(|s| !s.is_empty())
                            });
                        let mut category: Option<String> = None;
                        let mut description: Option<String> = None;
                        if let Some(meta_items) =
                            obj.get("items").and_then(serde_json::Value::as_array)
                        {
                            for m in meta_items {
                                let k = m
                                    .get("name")
                                    .and_then(serde_json::Value::as_str)
                                    .unwrap_or_default()
                                    .trim();
                                let val = m
                                    .get("value")
                                    .and_then(serde_json::Value::as_str)
                                    .map(normalize_whitespace)
                                    .filter(|s| !s.is_empty());
                                if let Some(val) = val {
                                    if category.is_none()
                                        && matches!(k, "语种" | "学科" | "资源类型" | "类型")
                                    {
                                        category = Some(val);
                                    } else if description.is_none()
                                        && matches!(k, "简介" | "描述" | "说明")
                                    {
                                        description = Some(val);
                                    }
                                }
                            }
                        }
                        if description.is_none() {
                            description = obj
                                .get("nickName")
                                .and_then(serde_json::Value::as_str)
                                .map(normalize_whitespace)
                                .filter(|s| !s.is_empty());
                        }
                        let first_service = obj
                            .get("tenantServiceList")
                            .and_then(serde_json::Value::as_array)
                            .and_then(|arr| arr.first())
                            .and_then(serde_json::Value::as_object);
                        let access_type = first_service
                            .and_then(|s| s.get("proxyType"))
                            .and_then(serde_json::Value::as_str)
                            .map(normalize_whitespace)
                            .filter(|s| !s.is_empty());
                        let url = first_service
                            .and_then(|s| s.get("serviceUrl"))
                            .and_then(serde_json::Value::as_str)
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(|u| resolve_relative_url(source_url, u))
                            .unwrap_or_else(|| {
                                if let Some(ref entity_id) = id {
                                    resolve_relative_url(source_url, &format!("/dbs/{entity_id}"))
                                } else {
                                    source_url.to_owned()
                                }
                            });
                        items.push(OffCampusEResourceItem {
                            id,
                            name,
                            category,
                            access_type,
                            url,
                            description,
                        });
                    }
                }
                return Ok(OffCampusEResourcesOverview {
                    page_title: "清华大学图书馆智能资源网关".to_owned(),
                    source_url: source_url.to_owned(),
                    login_url: None,
                    search_placeholder: None,
                    categories,
                    items,
                });
            }
        }
        let raw: RawEResourcesEnvelopeJson = serde_json::from_str(trimmed)?;
        let items = raw
            .items
            .into_iter()
            .filter_map(|item| {
                let name = normalize_whitespace(&item.name);
                if name.is_empty() {
                    return None;
                }
                let resolved_url = if item.url.trim().is_empty() {
                    source_url.to_owned()
                } else {
                    resolve_relative_url(source_url, item.url.trim())
                };
                Some(OffCampusEResourceItem {
                    id: clean_opt(item.id),
                    name,
                    category: clean_opt(item.category),
                    access_type: clean_opt(item.access_type),
                    url: resolved_url,
                    description: clean_opt(item.description),
                })
            })
            .collect();
        return Ok(OffCampusEResourcesOverview {
            page_title: raw
                .page_title
                .map(|s| normalize_whitespace(&s))
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "电子资源校外访问导航".to_owned()),
            source_url: source_url.to_owned(),
            login_url: None,
            search_placeholder: None,
            categories: raw
                .categories
                .into_iter()
                .map(|c| normalize_whitespace(&c))
                .filter(|c| !c.is_empty())
                .collect(),
            items,
        });
    }

    if trimmed.starts_with('[') {
        let raw_items: Vec<RawEResourceItemJson> = serde_json::from_str(trimmed)?;
        let items = raw_items
            .into_iter()
            .filter_map(|item| {
                let name = normalize_whitespace(&item.name);
                if name.is_empty() {
                    return None;
                }
                let resolved_url = if item.url.trim().is_empty() {
                    source_url.to_owned()
                } else {
                    resolve_relative_url(source_url, item.url.trim())
                };
                Some(OffCampusEResourceItem {
                    id: clean_opt(item.id),
                    name,
                    category: clean_opt(item.category),
                    access_type: clean_opt(item.access_type),
                    url: resolved_url,
                    description: clean_opt(item.description),
                })
            })
            .collect();
        return Ok(OffCampusEResourcesOverview {
            page_title: "电子资源校外访问导航".to_owned(),
            source_url: source_url.to_owned(),
            login_url: None,
            search_placeholder: None,
            categories: Vec::new(),
            items,
        });
    }

    let document = Html::parse_document(trimmed);
    let page_title = extract_html_title(&document)
        .unwrap_or_else(|| "电子资源校外访问导航".to_owned());

    let login_sel = Selector::parse("a#gologin, a[href*='gologin']").expect("static selector");
    let login_url = document
        .select(&login_sel)
        .next()
        .and_then(|el| el.value().attr("href"))
        .map(|href| resolve_relative_url(source_url, href));

    let search_sel = Selector::parse("input#search, input[type='search']").expect("static selector");
    let search_placeholder = document
        .select(&search_sel)
        .next()
        .and_then(|el| el.value().attr("placeholder"))
        .map(normalize_whitespace)
        .filter(|s| !s.is_empty());

    let cat_sel = Selector::parse(
        ".facet-item, .db-category, .subject-item, ul.ztree li a, .filter-label",
    )
    .expect("static selector");
    let mut categories = Vec::new();
    for el in document.select(&cat_sel) {
        let label = normalize_whitespace(&el.text().collect::<Vec<_>>().join(" "));
        if !label.is_empty() && !categories.contains(&label) {
            categories.push(label);
        }
    }

    // Extract database cards/items or direct `/dbs/` / `/godb/` links, ignoring template placeholders.
    let mut items = Vec::new();
    let card_sel = Selector::parse(".db-item, .database-item, .resource-item").expect("static selector");
    let link_sel = Selector::parse("a[href]").expect("static selector");
    let desc_sel = Selector::parse(".db-desc, .description, p").expect("static selector");
    let tag_sel = Selector::parse(".db-category, .badge, .tag").expect("static selector");

    for card in document.select(&card_sel) {
        let Some(link) = card.select(&link_sel).next() else {
            continue;
        };
        let Some(href) = link.value().attr("href") else {
            continue;
        };
        if href.contains("{{") || href.starts_with("javascript:") {
            continue;
        }
        let name = normalize_whitespace(&link.text().collect::<Vec<_>>().join(" "));
        if name.is_empty() || name.contains("{{") {
            continue;
        }
        let id = card
            .value()
            .attr("data-id")
            .map(str::to_owned)
            .or_else(|| extract_dbs_id(href));
        let category = card
            .select(&tag_sel)
            .next()
            .map(|el| normalize_whitespace(&el.text().collect::<Vec<_>>().join(" ")))
            .filter(|s| !s.is_empty());
        let description = card
            .select(&desc_sel)
            .next()
            .map(|el| normalize_whitespace(&el.text().collect::<Vec<_>>().join(" ")))
            .filter(|s| !s.is_empty() && s != &name);
        let access_type = infer_eresource_access_type(href);
        items.push(OffCampusEResourceItem {
            id,
            name,
            category,
            access_type,
            url: resolve_relative_url(source_url, href),
            description,
        });
    }

    if items.is_empty() {
        let direct_sel =
            Selector::parse("a[href*='/dbs/'], a[href*='/godb/']").expect("static selector");
        for link in document.select(&direct_sel) {
            let Some(href) = link.value().attr("href") else {
                continue;
            };
            if href.contains("{{") || href.starts_with("javascript:") {
                continue;
            }
            let name = normalize_whitespace(&link.text().collect::<Vec<_>>().join(" "));
            if name.is_empty() || name.contains("{{") {
                continue;
            }
            items.push(OffCampusEResourceItem {
                id: extract_dbs_id(href),
                name,
                category: None,
                access_type: infer_eresource_access_type(href),
                url: resolve_relative_url(source_url, href),
                description: None,
            });
        }
    }

    Ok(OffCampusEResourcesOverview {
        page_title,
        source_url: source_url.to_owned(),
        login_url,
        search_placeholder,
        categories,
        items,
    })
}

#[derive(Debug, Deserialize)]
struct RawRegulationsJson {
    #[serde(default)]
    page_title: Option<String>,
    #[serde(default)]
    categories: Vec<RegulationCategory>,
    #[serde(default, alias = "records", alias = "list")]
    notices: Vec<RegulationNotice>,
}

/// Parses HTML or JSON returned by `https://gzzdjs.tsinghua.edu.cn/index.html`.
pub fn parse_regulations_index(
    body: &str,
    source_url: &str,
) -> Result<RegulationsIndex, CampusExtrasError> {
    let trimmed = body.trim();
    if trimmed.is_empty() {
        return Err(CampusExtrasError::Parse(
            "empty response from regulations index portal".to_owned(),
        ));
    }

    if trimmed.starts_with('{') {
        let raw: RawRegulationsJson = serde_json::from_str(trimmed)?;
        return Ok(RegulationsIndex {
            page_title: raw
                .page_title
                .map(|s| normalize_whitespace(&s))
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "清华大学规章制度检索".to_owned()),
            source_url: source_url.to_owned(),
            requires_sso: false,
            categories: raw.categories,
            notices: raw.notices,
        });
    }

    let document = Html::parse_document(trimmed);
    let page_title = extract_html_title(&document)
        .unwrap_or_else(|| "清华大学规章制度检索".to_owned());
    let requires_sso = looks_like_tsinghua_sso(&page_title, trimmed);

    if requires_sso {
        return Ok(RegulationsIndex {
            page_title,
            source_url: source_url.to_owned(),
            requires_sso: true,
            categories: Vec::new(),
            notices: Vec::new(),
        });
    }

    let cat_sel = Selector::parse(
        ".category-list li a, .catalog-list li a, nav .cat-item a, ul.categories li a",
    )
    .expect("static selector");
    let mut categories = Vec::new();
    for el in document.select(&cat_sel) {
        let raw_text = normalize_whitespace(&el.text().collect::<Vec<_>>().join(" "));
        if raw_text.is_empty() {
            continue;
        }
        let (name, count) = split_label_and_count(&raw_text);
        if name.is_empty() {
            continue;
        }
        let href = el
            .value()
            .attr("href")
            .filter(|h| !h.is_empty() && !h.starts_with("javascript:") && *h != "#")
            .map(|h| resolve_relative_url(source_url, h));
        let id = el.value().attr("data-id").map(str::to_owned);
        categories.push(RegulationCategory {
            id,
            name,
            count,
            url: href,
        });
    }

    let notice_li_sel = Selector::parse(
        ".notice-list li, .announcement-list li, .reg-list li, ul.news-list li",
    )
    .expect("static selector");
    let link_sel = Selector::parse("a[href]").expect("static selector");
    let date_sel = Selector::parse("span.date, span.time, span").expect("static selector");

    let mut notices = Vec::new();
    for li in document.select(&notice_li_sel) {
        let Some(link) = li.select(&link_sel).next() else {
            continue;
        };
        let title = normalize_whitespace(&link.text().collect::<Vec<_>>().join(" "));
        if title.is_empty() {
            continue;
        }
        let url = link
            .value()
            .attr("href")
            .filter(|h| !h.is_empty() && !h.starts_with("javascript:") && *h != "#")
            .map(|h| resolve_relative_url(source_url, h));
        let publish_date = li
            .select(&date_sel)
            .find_map(|el| {
                let text = normalize_whitespace(&el.text().collect::<Vec<_>>().join(" "));
                if text != title && looks_like_date(&text) {
                    Some(text)
                } else {
                    None
                }
            });
        let category = li
            .value()
            .attr("data-category")
            .map(normalize_whitespace)
            .filter(|s| !s.is_empty());
        notices.push(RegulationNotice {
            title,
            publish_date,
            category,
            url,
        });
    }

    if categories.is_empty() && notices.is_empty() {
        let fallback_sel = Selector::parse("nav a[href], aside a[href], ul li a[href], .menu a[href], .tree a[href]")
            .expect("static selector");
        for el in document.select(&fallback_sel) {
            let raw_text = normalize_whitespace(&el.text().collect::<Vec<_>>().join(" "));
            if raw_text.is_empty()
                || raw_text.chars().count() < 2
                || matches!(
                    raw_text.as_str(),
                    "首页" | "主页" | "登录" | "退出" | "帮助" | "联系我们" | "返回" | "更多"
                )
            {
                continue;
            }
            let Some(href) = el
                .value()
                .attr("href")
                .map(str::trim)
                .filter(|h| !h.is_empty() && !h.starts_with("javascript:") && *h != "#")
            else {
                continue;
            };
            let (name, count) = split_label_and_count(&raw_text);
            if name.is_empty() || categories.iter().any(|c| c.name == name) {
                continue;
            }
            categories.push(RegulationCategory {
                id: el.value().attr("data-id").map(str::to_owned),
                name,
                count,
                url: Some(resolve_relative_url(source_url, href)),
            });
        }
    }

    if categories.is_empty() && notices.is_empty() && looks_like_spa_shell(trimmed) {
        notices.push(RegulationNotice {
            title: "SPA shell detected: regulations index requires client-side JS rendering or authenticated API".to_owned(),
            publish_date: None,
            category: Some("diagnostic".to_owned()),
            url: None,
        });
    }

    Ok(RegulationsIndex {
        page_title,
        source_url: source_url.to_owned(),
        requires_sso: false,
        categories,
        notices,
    })
}

#[derive(Debug, Deserialize)]
struct RawBuildingRoomJson {
    #[serde(default, alias = "id", alias = "buildingId")]
    building_id: Option<String>,
    #[serde(default, alias = "name", alias = "buildingName")]
    building_name: String,
    #[serde(default, alias = "totalRooms", alias = "roomCount")]
    room_count: Option<u32>,
    #[serde(default, alias = "availableRooms", alias = "availableCount")]
    available_count: Option<u32>,
    #[serde(default, alias = "openHours")]
    open_hours: Option<String>,
    #[serde(default, alias = "url", alias = "bookingUrl")]
    booking_url: Option<String>,
}

#[derive(Debug, Deserialize)]
struct RawTeachingRoomsJson {
    #[serde(default)]
    page_title: Option<String>,
    #[serde(default)]
    notices: Vec<String>,
    #[serde(default, alias = "data", alias = "list")]
    buildings: Vec<RawBuildingRoomJson>,
}

/// Parses HTML or JSON returned by `https://jxlytj.tsinghua.edu.cn/`.
pub fn parse_teaching_building_rooms_overview(
    body: &str,
    source_url: &str,
) -> Result<TeachingBuildingRoomsOverview, CampusExtrasError> {
    let trimmed = body.trim();
    if trimmed.is_empty() {
        return Err(CampusExtrasError::Parse(
            "empty response from teaching building study rooms portal".to_owned(),
        ));
    }

    if trimmed.starts_with('{') {
        let value: serde_json::Value = serde_json::from_str(trimmed)?;
        // Support `/site/api/site/scene/list` envelope (`{"code": 200, "data": [...]}`).
        if let Some(scene_arr) = value.get("data").and_then(|v| v.as_array()) {
            let buildings: Vec<TeachingBuildingRoomSummary> = scene_arr
                .iter()
                .filter_map(|item| {
                    let name = item
                        .get("sceneName")
                        .or_else(|| item.get("buildingName"))
                        .or_else(|| item.get("name"))
                        .and_then(|v| v.as_str())
                        .map(normalize_whitespace)
                        .filter(|s| !s.is_empty())?;
                    let id = item
                        .get("uuid")
                        .or_else(|| item.get("sceneUuid"))
                        .or_else(|| item.get("id"))
                        .and_then(|v| v.as_str())
                        .map(normalize_whitespace)
                        .filter(|s| !s.is_empty());
                    let open_hours = item
                        .get("openTime")
                        .or_else(|| item.get("openHours"))
                        .and_then(|v| v.as_str())
                        .map(normalize_whitespace)
                        .filter(|s| !s.is_empty());
                    Some(TeachingBuildingRoomSummary {
                        building_id: id,
                        building_name: name,
                        room_count: item
                            .get("roomCount")
                            .or_else(|| item.get("siteCount"))
                            .and_then(|v| v.as_u64())
                            .map(|n| n as u32),
                        available_count: item
                            .get("availableCount")
                            .and_then(|v| v.as_u64())
                            .map(|n| n as u32),
                        open_hours,
                        booking_url: Some(source_url.to_owned()),
                    })
                })
                .collect();
            if !buildings.is_empty() {
                return Ok(TeachingBuildingRoomsOverview {
                    page_title: "教学楼研讨间预约".to_owned(),
                    source_url: source_url.to_owned(),
                    requires_sso: false,
                    notices: Vec::new(),
                    buildings,
                });
            }
        }

        let raw: RawTeachingRoomsJson = serde_json::from_value(value)?;
        let buildings = raw
            .buildings
            .into_iter()
            .filter_map(|b| {
                let building_name = normalize_whitespace(&b.building_name);
                if building_name.is_empty() {
                    return None;
                }
                Some(TeachingBuildingRoomSummary {
                    building_id: clean_opt(b.building_id),
                    building_name,
                    room_count: b.room_count,
                    available_count: b.available_count,
                    open_hours: clean_opt(b.open_hours),
                    booking_url: clean_opt(b.booking_url)
                        .map(|u| resolve_relative_url(source_url, &u)),
                })
            })
            .collect();
        return Ok(TeachingBuildingRoomsOverview {
            page_title: raw
                .page_title
                .map(|s| normalize_whitespace(&s))
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "教学楼研讨间预约".to_owned()),
            source_url: source_url.to_owned(),
            requires_sso: false,
            notices: raw
                .notices
                .into_iter()
                .map(|n| normalize_whitespace(&n))
                .filter(|n| !n.is_empty())
                .collect(),
            buildings,
        });
    }

    let document = Html::parse_document(trimmed);
    let page_title = extract_html_title(&document)
        .unwrap_or_else(|| "教学楼研讨间预约".to_owned());
    let requires_sso = looks_like_tsinghua_sso(&page_title, trimmed);

    if requires_sso {
        return Ok(TeachingBuildingRoomsOverview {
            page_title,
            source_url: source_url.to_owned(),
            requires_sso: true,
            notices: Vec::new(),
            buildings: Vec::new(),
        });
    }

    let notice_sel = Selector::parse(".notice, .announcement, .tips-item").expect("static selector");
    let mut notices = Vec::new();
    for el in document.select(&notice_sel) {
        let text = normalize_whitespace(&el.text().collect::<Vec<_>>().join(" "));
        if !text.is_empty() && !notices.contains(&text) {
            notices.push(text);
        }
    }

    let card_sel = Selector::parse(".building-card, .building-item, tr[data-building-id]")
        .expect("static selector");
    let name_sel = Selector::parse(".building-name, h3, h4, td.name, a").expect("static selector");
    let hours_sel = Selector::parse(".open-hours, td.hours").expect("static selector");
    let link_sel = Selector::parse("a[href]").expect("static selector");

    let mut buildings = Vec::new();
    for card in document.select(&card_sel) {
        let Some(name_el) = card.select(&name_sel).next() else {
            continue;
        };
        let building_name = normalize_whitespace(&name_el.text().collect::<Vec<_>>().join(" "));
        if building_name.is_empty() {
            continue;
        }
        let building_id = card
            .value()
            .attr("data-building-id")
            .or_else(|| card.value().attr("data-id"))
            .map(str::to_owned);
        let room_count = card
            .value()
            .attr("data-room-count")
            .and_then(|v| v.trim().parse::<u32>().ok());
        let available_count = card
            .value()
            .attr("data-available-count")
            .and_then(|v| v.trim().parse::<u32>().ok());
        let open_hours = card
            .select(&hours_sel)
            .next()
            .map(|el| normalize_whitespace(&el.text().collect::<Vec<_>>().join(" ")))
            .filter(|s| !s.is_empty());
        let booking_url = card
            .select(&link_sel)
            .next()
            .and_then(|el| el.value().attr("href"))
            .filter(|h| !h.is_empty() && !h.starts_with("javascript:") && *h != "#")
            .map(|h| resolve_relative_url(source_url, h));

        buildings.push(TeachingBuildingRoomSummary {
            building_id,
            building_name,
            room_count,
            available_count,
            open_hours,
            booking_url,
        });
    }

    if buildings.is_empty() && looks_like_spa_shell(trimmed) {
        notices.push(
            "SPA shell detected: jxlytj.tsinghua.edu.cn requires authenticated /site API session (use TeachingStudyRoomAdapter)"
                .to_owned(),
        );
    }

    Ok(TeachingBuildingRoomsOverview {
        page_title,
        source_url: source_url.to_owned(),
        requires_sso: false,
        notices,
        buildings,
    })
}

fn looks_like_spa_shell(html: &str) -> bool {
    let lower = html.to_ascii_lowercase();
    (lower.contains("id=\"app\"")
        || lower.contains("id='app'")
        || lower.contains("id=\"root\"")
        || lower.contains("id='root'")
        || lower.contains("<noscript>")
        || lower.contains("doesn't work properly without javascript"))
        && lower.contains("<script")
}

/// Parses HTML returned by `http://dagdzkf.tsinghua.edu.cn/`.
pub fn parse_archive_destination_overview(
    body: &str,
    source_url: &str,
) -> Result<ArchiveDestinationOverview, CampusExtrasError> {
    let trimmed = body.trim();
    if trimmed.is_empty() {
        return Err(CampusExtrasError::Parse(
            "empty response from archive destination query portal".to_owned(),
        ));
    }

    let document = Html::parse_document(trimmed);
    let page_title = extract_html_title(&document)
        .unwrap_or_else(|| "档案馆自定义查询".to_owned());

    let h2_sel = Selector::parse(".data-title h2, h1, h2").expect("static selector");
    let heading = document
        .select(&h2_sel)
        .next()
        .map(|el| normalize_whitespace(&el.text().collect::<Vec<_>>().join(" ")))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| page_title.clone());

    let h4_sel = Selector::parse(".data-title h4, .subtitle").expect("static selector");
    let subtitle = document
        .select(&h4_sel)
        .next()
        .map(|el| normalize_whitespace(&el.text().collect::<Vec<_>>().join(" ")))
        .filter(|s| !s.is_empty());

    let item_sel = Selector::parse(".form-item").expect("static selector");
    let label_sel = Selector::parse(".form-lable, .form-label, label").expect("static selector");
    let input_sel = Selector::parse("input, select").expect("static selector");
    let mut query_fields = Vec::new();
    for item in document.select(&item_sel) {
        let Some(label_el) = item.select(&label_sel).next() else {
            continue;
        };
        let raw_label = normalize_whitespace(&label_el.text().collect::<Vec<_>>().join(" "));
        // Skip unrendered Vue template placeholders such as `{{item.name}}`.
        if raw_label.is_empty() || raw_label.contains("{{") {
            continue;
        }
        let required = raw_label.contains('*');
        let name = raw_label
            .replace('*', "")
            .trim()
            .trim_end_matches(&['：', ':'][..])
            .to_owned();
        if name.is_empty() {
            continue;
        }
        let input_el = item.select(&input_sel).next();
        let input_type = input_el
            .and_then(|el| el.value().attr("type"))
            .unwrap_or("text")
            .to_owned();
        let placeholder = input_el
            .and_then(|el| el.value().attr("placeholder"))
            .map(normalize_whitespace)
            .filter(|s| !s.is_empty() && !s.contains("{{"));
        query_fields.push(ArchiveQueryField {
            name,
            required,
            input_type,
            placeholder,
        });
    }

    let notice_sel = Selector::parse(".tips .content, .notice, .query-note").expect("static selector");
    let mut notices = Vec::new();
    for el in document.select(&notice_sel) {
        let text = normalize_whitespace(&el.text().collect::<Vec<_>>().join(" "));
        if !text.is_empty() && !text.contains("{{") && !notices.contains(&text) {
            notices.push(text);
        }
    }

    let query_api_hint = if trimmed.contains("/data/get/info") {
        Some("/data/get/info".to_owned())
    } else {
        None
    };

    Ok(ArchiveDestinationOverview {
        page_title,
        heading,
        subtitle,
        source_url: source_url.to_owned(),
        query_fields,
        notices,
        query_api_hint,
    })
}

fn extract_html_title(document: &Html) -> Option<String> {
    let title_sel = Selector::parse("title").expect("static selector");
    document
        .select(&title_sel)
        .next()
        .map(|el| normalize_whitespace(&el.text().collect::<Vec<_>>().join(" ")))
        .filter(|s| !s.is_empty())
}

fn looks_like_tsinghua_sso(page_title: &str, body: &str) -> bool {
    page_title.contains("用户电子身份服务系统")
        || page_title.contains("统一身份认证")
        || body.contains("id.tsinghua.edu.cn/do/off/ui/auth/login")
        || body.contains("/do/off/ui/auth/login/form/")
        || body.contains("oauth.tsinghua.edu.cn/lb-auth")
        || body.contains(r#"name="j_password""#)
}

fn extract_dbs_id(href: &str) -> Option<String> {
    let (_, tail) = href.split_once("/dbs/")?;
    let id = tail.split(&['/', '?', '#'][..]).next()?.trim();
    if id.is_empty() || id.contains("{{") {
        None
    } else {
        Some(id.to_owned())
    }
}

fn infer_eresource_access_type(href: &str) -> Option<String> {
    if href.contains("/godb/openAthens") {
        Some("OpenAthens".to_owned())
    } else if href.contains("/godb/yitproxy") {
        Some("CARSI/Proxy".to_owned())
    } else if href.contains("/dbs/") {
        Some("DatabaseDetail".to_owned())
    } else {
        None
    }
}

fn split_label_and_count(raw: &str) -> (String, Option<u32>) {
    for (open, close) in [('(', ')'), ('（', '）')] {
        if let Some(pos) = raw.rfind(open) {
            let tail = &raw[pos + open.len_utf8()..];
            if let Some(num_str) = tail.strip_suffix(close) {
                if let Ok(count) = num_str.trim().parse::<u32>() {
                    return (raw[..pos].trim().to_owned(), Some(count));
                }
            }
        }
    }
    (raw.trim().to_owned(), None)
}

fn looks_like_date(raw: &str) -> bool {
    let trimmed = raw.trim();
    trimmed.len() >= 8
        && trimmed.chars().take(4).all(|c| c.is_ascii_digit())
        && (trimmed.contains('-') || trimmed.contains('.') || trimmed.contains('/'))
}

fn resolve_relative_url(base_url: &str, href: &str) -> String {
    if href.starts_with("http://") || href.starts_with("https://") {
        return href.to_owned();
    }
    if let Ok(base) = Url::parse(base_url) {
        if let Ok(joined) = base.join(href) {
            return joined.to_string();
        }
    }
    href.to_owned()
}

fn clean_opt(value: Option<String>) -> Option<String> {
    value
        .map(|s| normalize_whitespace(&s))
        .filter(|s| !s.is_empty())
}

fn normalize_whitespace(raw: &str) -> String {
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_ERESOURCES_HTML: &str = r#"
    <!DOCTYPE html>
    <html>
    <head><title>清华大学图书馆电子资源校外访问导航</title></head>
    <body>
      <a id="gologin" href="https://tlink.lib.tsinghua.edu.cn">登录</a>
      <input id="search" type="text" placeholder="请输入数据库名称" />
      <div class="facet-item">综合数据库</div>
      <div class="facet-item">外文期刊</div>
      <div class="db-item" data-id="101">
        <a href="/dbs/101">CNKI 中国知网</a>
        <span class="db-category">综合数据库</span>
        <p class="db-desc">中文学术期刊与博硕士学位论文全文数据库</p>
      </div>
      <div class="db-item">
        <a href="/godb/openAthens/?returnUrl=https://ieeexplore.ieee.org">IEEE Xplore</a>
        <span class="db-category">外文期刊</span>
      </div>
    </body>
    </html>
    "#;

    const SAMPLE_ERESOURCES_JSON: &str = r#"{
        "page_title": "电子资源校外访问导航",
        "categories": ["综合", "工程"],
        "records": [
            {
                "tableEntityId": "202",
                "dbName": "Web of Science",
                "subject": "综合",
                "accessMode": "CARSI",
                "serviceUrl": "/dbs/202",
                "summary": "引文索引数据库"
            }
        ]
    }"#;

    const SAMPLE_REGULATIONS_HTML: &str = r#"
    <!DOCTYPE html>
    <html>
    <head><title>清华大学规章制度检索</title></head>
    <body>
      <ul class="category-list">
        <li><a data-id="1" href="/cat/1">教学科研（42）</a></li>
        <li><a data-id="2" href="/cat/2">学生管理(18)</a></li>
      </ul>
      <ul class="notice-list">
        <li data-category="教学科研">
          <a href="/doc/1001">清华大学本科生学籍管理规定</a>
          <span class="date">2026-09-01</span>
        </li>
      </ul>
    </body>
    </html>
    "#;

    const SAMPLE_SSO_HTML: &str = r#"
    <!DOCTYPE html>
    <html>
    <head><title>清华大学用户电子身份服务系统</title></head>
    <body><form action="/do/off/ui/auth/login/form/abc"></form></body>
    </html>
    "#;

    const SAMPLE_TEACHING_ROOMS_HTML: &str = r#"
    <!DOCTYPE html>
    <html>
    <head><title>教学楼研讨间预约</title></head>
    <body>
      <div class="notice">研讨间需提前1天预约，使用前请刷校园卡签到。</div>
      <div class="building-card" data-building-id="6" data-room-count="12" data-available-count="5">
        <h3 class="building-name">第六教学楼</h3>
        <span class="open-hours">08:00-22:00</span>
        <a href="/building/6">预约</a>
      </div>
    </body>
    </html>
    "#;

    const SAMPLE_ARCHIVE_HTML: &str = r#"
    <!DOCTYPE html>
    <html lang="zh-CN">
    <head><title>档案馆自定义查询</title></head>
    <body>
      <div class="data-title">
        <h2>清华大学人事档案转递去向查询</h2>
        <h4>仅显示从清华转出的档案信息</h4>
      </div>
      <div class="form-item">
        <div class="form-lable">姓名<span>*</span></div>
        <input type="text" placeholder="请输入姓名" />
      </div>
      <div class="form-item">
        <div class="form-lable">学号/工号<span>*</span></div>
        <input type="text" placeholder="请输入学号或工号" />
      </div>
      <div class="tips"><div class="content">如需人工核实请联系档案馆人事档案室。</div></div>
      <script>postWithLogin(params.urlPrefix + '/data/get/info', data);</script>
    </body>
    </html>
    "#;

    #[test]
    fn parses_off_campus_eresources_html() {
        let overview =
            parse_off_campus_eresources(SAMPLE_ERESOURCES_HTML, OFF_CAMPUS_ERESOURCES_URL)
                .expect("should parse eresources HTML");
        assert_eq!(overview.page_title, "清华大学图书馆电子资源校外访问导航");
        assert_eq!(
            overview.login_url.as_deref(),
            Some("https://tlink.lib.tsinghua.edu.cn")
        );
        assert_eq!(overview.search_placeholder.as_deref(), Some("请输入数据库名称"));
        assert_eq!(overview.categories, vec!["综合数据库", "外文期刊"]);
        assert_eq!(overview.items.len(), 2);
        assert_eq!(overview.items[0].id.as_deref(), Some("101"));
        assert_eq!(overview.items[0].name, "CNKI 中国知网");
        assert_eq!(overview.items[0].access_type.as_deref(), Some("DatabaseDetail"));
        assert_eq!(
            overview.items[0].url,
            "https://tlink.lib.tsinghua.edu.cn/dbs/101"
        );
        assert_eq!(overview.items[1].access_type.as_deref(), Some("OpenAthens"));
    }

    #[test]
    fn parses_off_campus_eresources_json() {
        let overview =
            parse_off_campus_eresources(SAMPLE_ERESOURCES_JSON, OFF_CAMPUS_ERESOURCES_URL)
                .expect("should parse eresources JSON");
        assert_eq!(overview.categories, vec!["综合", "工程"]);
        assert_eq!(overview.items.len(), 1);
        assert_eq!(overview.items[0].id.as_deref(), Some("202"));
        assert_eq!(overview.items[0].name, "Web of Science");
        assert_eq!(
            overview.items[0].url,
            "https://tlink.lib.tsinghua.edu.cn/dbs/202"
        );
    }

    #[test]
    fn parses_regulations_index_html_and_sso_redirect() {
        let idx = parse_regulations_index(SAMPLE_REGULATIONS_HTML, REGULATIONS_INDEX_URL)
            .expect("should parse regulations HTML");
        assert!(!idx.requires_sso);
        assert_eq!(idx.categories.len(), 2);
        assert_eq!(idx.categories[0].name, "教学科研");
        assert_eq!(idx.categories[0].count, Some(42));
        assert_eq!(idx.categories[1].name, "学生管理");
        assert_eq!(idx.categories[1].count, Some(18));
        assert_eq!(idx.notices.len(), 1);
        assert_eq!(idx.notices[0].title, "清华大学本科生学籍管理规定");
        assert_eq!(idx.notices[0].publish_date.as_deref(), Some("2026-09-01"));
        assert_eq!(
            idx.notices[0].url.as_deref(),
            Some("https://gzzdjs.tsinghua.edu.cn/doc/1001")
        );

        let sso = parse_regulations_index(SAMPLE_SSO_HTML, REGULATIONS_INDEX_URL)
            .expect("should detect SSO redirect");
        assert!(sso.requires_sso);
        assert!(sso.categories.is_empty());
    }

    #[test]
    fn parses_teaching_building_rooms_html_and_sso() {
        let overview = parse_teaching_building_rooms_overview(
            SAMPLE_TEACHING_ROOMS_HTML,
            TEACHING_BUILDING_ROOMS_URL,
        )
        .expect("should parse teaching building rooms HTML");
        assert!(!overview.requires_sso);
        assert_eq!(overview.notices.len(), 1);
        assert_eq!(overview.buildings.len(), 1);
        assert_eq!(overview.buildings[0].building_id.as_deref(), Some("6"));
        assert_eq!(overview.buildings[0].building_name, "第六教学楼");
        assert_eq!(overview.buildings[0].room_count, Some(12));
        assert_eq!(overview.buildings[0].available_count, Some(5));
        assert_eq!(overview.buildings[0].open_hours.as_deref(), Some("08:00-22:00"));
        assert_eq!(
            overview.buildings[0].booking_url.as_deref(),
            Some("https://jxlytj.tsinghua.edu.cn/building/6")
        );

        let sso =
            parse_teaching_building_rooms_overview(SAMPLE_SSO_HTML, TEACHING_BUILDING_ROOMS_URL)
                .expect("should detect SSO redirect");
        assert!(sso.requires_sso);
        assert!(sso.buildings.is_empty());
    }

    #[test]
    fn parses_archive_destination_overview_html() {
        let overview =
            parse_archive_destination_overview(SAMPLE_ARCHIVE_HTML, ARCHIVE_DESTINATION_URL)
                .expect("should parse archive overview HTML");
        assert_eq!(overview.page_title, "档案馆自定义查询");
        assert_eq!(overview.heading, "清华大学人事档案转递去向查询");
        assert_eq!(
            overview.subtitle.as_deref(),
            Some("仅显示从清华转出的档案信息")
        );
        assert_eq!(overview.query_fields.len(), 2);
        assert_eq!(overview.query_fields[0].name, "姓名");
        assert!(overview.query_fields[0].required);
        assert_eq!(overview.notices.len(), 1);
        assert_eq!(overview.query_api_hint.as_deref(), Some("/data/get/info"));
    }

    #[test]
    fn parses_teaching_rooms_site_scene_list_json_and_diagnoses_spa_shells() {
        let scene_json = r#"{
            "code": 200,
            "data": [
                {"uuid": "sc-6", "sceneName": "六教研讨间", "openTime": "08:00-22:00"},
                {"uuid": "sc-3", "sceneName": "三教研讨间", "openTime": "08:00-21:30"}
            ]
        }"#;
        let overview =
            parse_teaching_building_rooms_overview(scene_json, TEACHING_BUILDING_ROOMS_URL)
                .expect("should parse /site/api/site/scene/list JSON");
        assert_eq!(overview.buildings.len(), 2);
        assert_eq!(overview.buildings[0].building_id.as_deref(), Some("sc-6"));
        assert_eq!(overview.buildings[0].building_name, "六教研讨间");
        assert_eq!(overview.buildings[0].open_hours.as_deref(), Some("08:00-22:00"));

        let spa_html = r#"<!doctype html><html><head><title>预约系统</title></head><body><noscript>JavaScript required</noscript><div id="app"></div><script src="/assets/index.js"></script></body></html>"#;
        let tsr_spa =
            parse_teaching_building_rooms_overview(spa_html, TEACHING_BUILDING_ROOMS_URL)
                .expect("should diagnose teaching rooms SPA shell");
        assert!(tsr_spa.buildings.is_empty());
        assert!(tsr_spa.notices.iter().any(|n| n.contains("SPA shell detected")));

        let reg_spa = parse_regulations_index(spa_html, REGULATIONS_INDEX_URL)
            .expect("should diagnose regulations SPA shell");
        assert!(reg_spa.categories.is_empty());
        assert!(reg_spa.notices.iter().any(|n| n.title.contains("SPA shell detected")));
    }
}
