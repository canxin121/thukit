//! Read-only Tsinghua 93001 Logistics Comprehensive Service (后勤综合服务) adapter.
//!
//! Targets the RuoYi Vue SPA backend at `https://93001.tsinghua.edu.cn`:
//! - **Public (unauthenticated)**:
//!   - `GET /logistics/portal/info/getUrl`
//!   - `GET /logistics/portal/info/notice/1`
//! - **Authenticated read-only** via separate phone + password JWT
//!   (`POST /logistics/loginWz` -> `Admin-Token` header):
//!   - Repairs: `/logistics/repair/app/list`, `/logistics/repair/app/order`,
//!     `/logistics/repair/app/info/{id}`
//!   - Dining: `/logistics/restaurant/app/list`, `/logistics/restaurant/app/ruleList`,
//!     `/logistics/restaurant/app/orderNum`, `/logistics/place/app/orderList`
//!   - Guest rooms: `/logistics/roomapp/app/queryHotelInfoListApp`,
//!     `/logistics/roomOrders/queryOrdersMasterListUser`
//!
//! ALL write submissions (repair submit, dining order, hotel booking) are
//! intentionally NOT implemented as native API calls; only their WebView URL
//! constants are exposed.

use std::fmt;

use reqwest::StatusCode;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use thiserror::Error;

use crate::transport::{CampusHttpTransport, TransportError};

/// Default origin for the Tsinghua 93001 Logistics Comprehensive Service.
pub const DEFAULT_LOGISTICS_BASE_URL: &str = "https://93001.tsinghua.edu.cn";

/// Public endpoint returning portal quick-link URLs.
pub const LOGISTICS_PORTAL_GET_URL_PATH: &str = "/logistics/portal/info/getUrl";

/// Public endpoint returning portal notices (channel `1`).
pub const LOGISTICS_PORTAL_NOTICE_PATH: &str = "/logistics/portal/info/notice/1";

/// Phone + password login endpoint returning a RuoYi JWT token.
pub const LOGISTICS_LOGIN_PATH: &str = "/logistics/loginWz";

/// Authenticated repair list endpoint.
pub const LOGISTICS_REPAIR_LIST_PATH: &str = "/logistics/repair/app/list";

/// Authenticated repair orders endpoint.
pub const LOGISTICS_REPAIR_ORDER_PATH: &str = "/logistics/repair/app/order";

/// Authenticated repair detail endpoint prefix (`/logistics/repair/app/info/{id}`).
pub const LOGISTICS_REPAIR_INFO_PREFIX: &str = "/logistics/repair/app/info";

/// Authenticated dining restaurant list endpoint.
pub const LOGISTICS_RESTAURANT_LIST_PATH: &str = "/logistics/restaurant/app/list";

/// Authenticated dining booking rules endpoint.
pub const LOGISTICS_RESTAURANT_RULE_LIST_PATH: &str = "/logistics/restaurant/app/ruleList";

/// Authenticated dining order count endpoint.
pub const LOGISTICS_RESTAURANT_ORDER_NUM_PATH: &str = "/logistics/restaurant/app/orderNum";

/// Authenticated dining / venue order list endpoint.
pub const LOGISTICS_PLACE_ORDER_LIST_PATH: &str = "/logistics/place/app/orderList";

/// Authenticated guest room / hotel list endpoint.
pub const LOGISTICS_HOTEL_LIST_PATH: &str = "/logistics/roomapp/app/queryHotelInfoListApp";

/// Authenticated user hotel orders endpoint.
pub const LOGISTICS_HOTEL_ORDERS_PATH: &str = "/logistics/roomOrders/queryOrdersMasterListUser";

/// HTTP header carrying the RuoYi JWT returned by `/logistics/loginWz`.
pub const LOGISTICS_TOKEN_HEADER: &str = "Admin-Token";

/// WebView URL for the 93001 logistics portal home.
pub const LOGISTICS_PORTAL_WEBVIEW_URL: &str = "https://93001.tsinghua.edu.cn/";

/// WebView URL for submitting a new repair request (write action delegated to WebView).
pub const LOGISTICS_REPAIR_SUBMIT_WEBVIEW_URL: &str =
    "https://93001.tsinghua.edu.cn/#/repair/submit";

/// WebView URL for placing a dining reservation/order (write action delegated to WebView).
pub const LOGISTICS_DINING_ORDER_WEBVIEW_URL: &str =
    "https://93001.tsinghua.edu.cn/#/restaurant/order";

/// WebView URL for booking a campus guest room/hotel (write action delegated to WebView).
pub const LOGISTICS_HOTEL_BOOKING_WEBVIEW_URL: &str =
    "https://93001.tsinghua.edu.cn/#/room/booking";

/// Authenticated session token returned by `POST /logistics/loginWz`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogisticsAuthSession {
    pub token: String,
    pub phone: Option<String>,
    pub user_name: Option<String>,
}

impl fmt::Debug for LogisticsAuthSession {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LogisticsAuthSession")
            .field("token", &"<redacted>")
            .field("phone", &self.phone)
            .field("user_name", &self.user_name)
            .finish()
    }
}

/// Portal service link returned by `GET /logistics/portal/info/getUrl`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogisticsPortalLink {
    pub key: String,
    pub title: Option<String>,
    pub url: String,
}

/// Public notice item returned by `GET /logistics/portal/info/notice/1`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogisticsNotice {
    pub id: String,
    pub title: String,
    pub content: Option<String>,
    pub notice_type: Option<String>,
    pub publish_time: Option<String>,
}

/// Summary of one repair record from `/logistics/repair/app/list` or `/order`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogisticsRepairOrder {
    pub id: String,
    pub order_no: Option<String>,
    pub title: Option<String>,
    pub category: Option<String>,
    pub location: Option<String>,
    pub status: Option<String>,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
}

/// Paginated list of repair orders.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogisticsRepairPage {
    pub total: u64,
    pub items: Vec<LogisticsRepairOrder>,
}

/// Detailed repair record returned by `/logistics/repair/app/info/{id}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogisticsRepairDetail {
    pub id: String,
    pub order_no: Option<String>,
    pub title: Option<String>,
    pub description: Option<String>,
    pub category: Option<String>,
    pub location: Option<String>,
    pub status: Option<String>,
    pub contact_phone: Option<String>,
    pub assignee: Option<String>,
    pub created_at: Option<String>,
    pub completed_at: Option<String>,
    pub remark: Option<String>,
}

/// Restaurant / dining venue item returned by `/logistics/restaurant/app/list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogisticsRestaurant {
    pub id: String,
    pub name: String,
    pub location: Option<String>,
    pub phone: Option<String>,
    pub open_hours: Option<String>,
    pub status: Option<String>,
    pub image_url: Option<String>,
}

/// Dining booking rule returned by `/logistics/restaurant/app/ruleList`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogisticsDiningRule {
    pub id: String,
    pub title: String,
    pub content: Option<String>,
    pub meal_type: Option<String>,
}

/// Dining order count summary returned by `/logistics/restaurant/app/orderNum`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogisticsDiningOrderCount {
    pub total: u64,
    pub active: Option<u64>,
    pub completed: Option<u64>,
}

/// Dining / venue reservation order returned by `/logistics/place/app/orderList`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogisticsDiningOrder {
    pub id: String,
    pub order_no: Option<String>,
    pub restaurant_name: Option<String>,
    pub meal_date: Option<String>,
    pub meal_period: Option<String>,
    pub guest_count: Option<u32>,
    pub status: Option<String>,
    pub created_at: Option<String>,
}

/// Guest room / hotel info item returned by `/logistics/roomapp/app/queryHotelInfoListApp`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogisticsHotelInfo {
    pub id: String,
    pub name: String,
    pub address: Option<String>,
    pub phone: Option<String>,
    pub description: Option<String>,
    pub min_price: Option<String>,
    pub image_url: Option<String>,
}

/// User guest-room booking order returned by `/logistics/roomOrders/queryOrdersMasterListUser`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogisticsHotelOrder {
    pub id: String,
    pub order_no: Option<String>,
    pub hotel_name: Option<String>,
    pub room_type: Option<String>,
    pub check_in_date: Option<String>,
    pub check_out_date: Option<String>,
    pub total_price: Option<String>,
    pub status: Option<String>,
    pub created_at: Option<String>,
}

/// Errors produced by [`LogisticsAdapter`] and its parsers.
#[derive(Debug, Error)]
pub enum LogisticsAdapterError {
    #[error("invalid logistics parameter: {0}")]
    InvalidInput(&'static str),
    #[error("logistics authentication failed or token expired: {0}")]
    AuthFailed(String),
    #[error(transparent)]
    Transport(#[from] TransportError),
    #[error("failed to decode logistics JSON response: {0}")]
    Json(#[from] serde_json::Error),
    #[error("logistics API returned error code {code}: {message}")]
    ApiError { code: i64, message: String },
    #[error("failed to parse logistics response: {0}")]
    Parse(String),
}

/// Read-only adapter for Tsinghua 93001 Logistics Comprehensive Service.
#[derive(Clone)]
pub struct LogisticsAdapter {
    transport: CampusHttpTransport,
    base_url: String,
}

impl LogisticsAdapter {
    /// Creates an adapter targeting `https://93001.tsinghua.edu.cn`.
    pub fn new(transport: CampusHttpTransport) -> Self {
        Self::with_base_url(transport, DEFAULT_LOGISTICS_BASE_URL)
    }

    /// Creates an adapter targeting a custom base URL (useful for testing).
    pub fn with_base_url(transport: CampusHttpTransport, base_url: impl Into<String>) -> Self {
        Self {
            transport,
            base_url: base_url.into().trim_end_matches('/').to_owned(),
        }
    }

    /// Fetches public portal URLs (`GET /logistics/portal/info/getUrl`, no auth).
    pub async fn get_portal_urls(&self) -> Result<Vec<LogisticsPortalLink>, LogisticsAdapterError> {
        let endpoint = format!("{}{}", self.base_url, LOGISTICS_PORTAL_GET_URL_PATH);
        let body = self.transport.get_text(&endpoint).await?;
        parse_logistics_portal_urls_json(&body)
    }

    /// Fetches public portal notices (`GET /logistics/portal/info/notice/1`, no auth).
    pub async fn list_portal_notices(&self) -> Result<Vec<LogisticsNotice>, LogisticsAdapterError> {
        let endpoint = format!("{}{}", self.base_url, LOGISTICS_PORTAL_NOTICE_PATH);
        let body = self.transport.get_text(&endpoint).await?;
        parse_logistics_notices_json(&body)
    }

    /// Authenticates with phone + password via `POST /logistics/loginWz` and
    /// returns a [`LogisticsAuthSession`] containing the `Admin-Token` JWT.
    pub async fn login_with_phone_password(
        &self,
        phone: &str,
        password: &str,
    ) -> Result<LogisticsAuthSession, LogisticsAdapterError> {
        let phone = phone.trim();
        if phone.is_empty() {
            return Err(LogisticsAdapterError::InvalidInput(
                "phone must not be empty",
            ));
        }
        if password.is_empty() {
            return Err(LogisticsAdapterError::InvalidInput(
                "password must not be empty",
            ));
        }
        let endpoint = format!("{}{}", self.base_url, LOGISTICS_LOGIN_PATH);
        let payload = json!({
            "username": phone,
            "phone": phone,
            "password": password,
        });
        let body = self.transport.post_json(&endpoint, &payload).await?;
        parse_logistics_login_json(&body, Some(phone))
    }

    async fn authed_get(
        &self,
        path: &str,
        token: &str,
        query: &[(&str, String)],
    ) -> Result<String, LogisticsAdapterError> {
        let clean_token = token.trim();
        if clean_token.is_empty() {
            return Err(LogisticsAdapterError::InvalidInput(
                "Admin-Token must not be empty",
            ));
        }
        let endpoint = format!("{}{}", self.base_url, path);
        let mut req = self
            .transport
            .client()
            .get(&endpoint)
            .header(LOGISTICS_TOKEN_HEADER, clean_token);
        if !query.is_empty() {
            req = req.query(query);
        }
        let response = self.transport.send(req).await.map_err(TransportError::Request)?;
        let status = response.status();
        let body = response.text().await.map_err(TransportError::Request)?;
        if status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN {
            return Err(LogisticsAdapterError::AuthFailed(format!(
                "HTTP {}",
                status.as_u16()
            )));
        }
        if !status.is_success() {
            return Err(LogisticsAdapterError::ApiError {
                code: status.as_u16() as i64,
                message: format!("HTTP {}", status.as_u16()),
            });
        }
        Ok(body)
    }

    /// Lists authenticated repair records (`GET /logistics/repair/app/list`).
    pub async fn list_repairs(
        &self,
        token: &str,
        page_num: Option<u32>,
        page_size: Option<u32>,
    ) -> Result<LogisticsRepairPage, LogisticsAdapterError> {
        let mut query = Vec::new();
        if let Some(p) = page_num {
            if p == 0 {
                return Err(LogisticsAdapterError::InvalidInput(
                    "page_num must be at least 1",
                ));
            }
            query.push(("pageNum", p.to_string()));
        }
        if let Some(s) = page_size {
            if s == 0 {
                return Err(LogisticsAdapterError::InvalidInput(
                    "page_size must be at least 1",
                ));
            }
            query.push(("pageSize", s.to_string()));
        }
        let body = self
            .authed_get(LOGISTICS_REPAIR_LIST_PATH, token, &query)
            .await?;
        parse_logistics_repair_page_json(&body)
    }

    /// Lists authenticated user repair orders (`GET /logistics/repair/app/order`).
    pub async fn list_repair_orders(
        &self,
        token: &str,
    ) -> Result<Vec<LogisticsRepairOrder>, LogisticsAdapterError> {
        let body = self
            .authed_get(LOGISTICS_REPAIR_ORDER_PATH, token, &[])
            .await?;
        Ok(parse_logistics_repair_page_json(&body)?.items)
    }

    /// Fetches detail for one repair record (`GET /logistics/repair/app/info/{id}`).
    pub async fn get_repair_detail(
        &self,
        token: &str,
        repair_id: &str,
    ) -> Result<LogisticsRepairDetail, LogisticsAdapterError> {
        let id = validate_safe_id(repair_id)?;
        let path = format!("{}/{}", LOGISTICS_REPAIR_INFO_PREFIX, id);
        let body = self.authed_get(&path, token, &[]).await?;
        parse_logistics_repair_detail_json(&body, &id)
    }

    /// Lists dining restaurants (`GET /logistics/restaurant/app/list`).
    pub async fn list_restaurants(
        &self,
        token: &str,
    ) -> Result<Vec<LogisticsRestaurant>, LogisticsAdapterError> {
        let body = self
            .authed_get(LOGISTICS_RESTAURANT_LIST_PATH, token, &[])
            .await?;
        parse_logistics_restaurants_json(&body)
    }

    /// Lists dining booking rules (`GET /logistics/restaurant/app/ruleList`).
    pub async fn list_dining_rules(
        &self,
        token: &str,
    ) -> Result<Vec<LogisticsDiningRule>, LogisticsAdapterError> {
        let body = self
            .authed_get(LOGISTICS_RESTAURANT_RULE_LIST_PATH, token, &[])
            .await?;
        parse_logistics_dining_rules_json(&body)
    }

    /// Fetches dining order counts (`GET /logistics/restaurant/app/orderNum`).
    pub async fn get_dining_order_num(
        &self,
        token: &str,
    ) -> Result<LogisticsDiningOrderCount, LogisticsAdapterError> {
        let body = self
            .authed_get(LOGISTICS_RESTAURANT_ORDER_NUM_PATH, token, &[])
            .await?;
        parse_logistics_dining_order_count_json(&body)
    }

    /// Lists user dining / venue orders (`GET /logistics/place/app/orderList`).
    pub async fn list_dining_orders(
        &self,
        token: &str,
    ) -> Result<Vec<LogisticsDiningOrder>, LogisticsAdapterError> {
        let body = self
            .authed_get(LOGISTICS_PLACE_ORDER_LIST_PATH, token, &[])
            .await?;
        parse_logistics_dining_orders_json(&body)
    }

    /// Lists campus guest rooms / hotels (`GET /logistics/roomapp/app/queryHotelInfoListApp`).
    pub async fn list_hotels(
        &self,
        token: &str,
    ) -> Result<Vec<LogisticsHotelInfo>, LogisticsAdapterError> {
        let body = self
            .authed_get(LOGISTICS_HOTEL_LIST_PATH, token, &[])
            .await?;
        parse_logistics_hotels_json(&body)
    }

    /// Lists user guest-room orders (`GET /logistics/roomOrders/queryOrdersMasterListUser`).
    pub async fn list_hotel_orders(
        &self,
        token: &str,
    ) -> Result<Vec<LogisticsHotelOrder>, LogisticsAdapterError> {
        let body = self
            .authed_get(LOGISTICS_HOTEL_ORDERS_PATH, token, &[])
            .await?;
        parse_logistics_hotel_orders_json(&body)
    }
}

fn validate_safe_id(raw: &str) -> Result<String, LogisticsAdapterError> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.len() > 64
        || trimmed.chars().any(char::is_control)
        || trimmed.contains(['/', '\\', '?', '#', '&', ' '])
        || trimmed.contains("..")
    {
        return Err(LogisticsAdapterError::InvalidInput("invalid repair_id"));
    }
    Ok(trimmed.to_owned())
}

fn value_as_clean_string(value: &Value) -> Option<String> {
    match value {
        Value::String(s) => {
            let trimmed = s.trim();
            if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("null") {
                None
            } else {
                Some(trimmed.to_owned())
            }
        }
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

fn value_as_u64(value: &Value) -> Option<u64> {
    match value {
        Value::Number(n) => n.as_u64(),
        Value::String(s) => s.trim().parse::<u64>().ok(),
        _ => None,
    }
}

fn pick_string(obj: &Map<String, Value>, keys: &[&str]) -> Option<String> {
    for key in keys {
        if let Some(v) = obj.get(*key).and_then(value_as_clean_string) {
            return Some(v);
        }
    }
    None
}

fn pick_u64(obj: &Map<String, Value>, keys: &[&str]) -> Option<u64> {
    for key in keys {
        if let Some(v) = obj.get(*key).and_then(value_as_u64) {
            return Some(v);
        }
    }
    None
}

fn check_ruoyi_status(root: &Value) -> Result<(), LogisticsAdapterError> {
    if let Some(obj) = root.as_object()
        && let Some(code_val) = obj.get("code")
        && let Some(code) = code_val
            .as_i64()
            .or_else(|| code_val.as_str().and_then(|s| s.trim().parse::<i64>().ok()))
    {
        if code == 401 {
            let msg = pick_string(obj, &["msg", "message"]).unwrap_or_else(|| "unauthorized".to_owned());
            return Err(LogisticsAdapterError::AuthFailed(msg));
        }
        if code != 200 && code != 0 {
            let msg = pick_string(obj, &["msg", "message"]).unwrap_or_default();
            return Err(LogisticsAdapterError::ApiError { code, message: msg });
        }
    }
    Ok(())
}

fn extract_ruoyi_array<'a>(
    root: &'a Value,
) -> Result<(&'a [Value], Option<u64>), LogisticsAdapterError> {
    check_ruoyi_status(root)?;
    if let Some(arr) = root.as_array() {
        return Ok((arr.as_slice(), Some(arr.len() as u64)));
    }
    let Some(obj) = root.as_object() else {
        return Err(LogisticsAdapterError::Parse(
            "expected JSON array or RuoYi envelope object".to_owned(),
        ));
    };
    let top_total = pick_u64(obj, &["total", "totalCount", "count"]);

    for key in ["rows", "data", "list", "records"] {
        if let Some(val) = obj.get(key) {
            if let Some(arr) = val.as_array() {
                return Ok((arr.as_slice(), top_total.or(Some(arr.len() as u64))));
            }
            if let Some(nested) = val.as_object() {
                let nested_total = pick_u64(nested, &["total", "totalCount", "count"]).or(top_total);
                for inner in ["rows", "list", "records", "data"] {
                    if let Some(arr) = nested.get(inner).and_then(Value::as_array) {
                        return Ok((arr.as_slice(), nested_total.or(Some(arr.len() as u64))));
                    }
                }
            }
        }
    }

    Err(LogisticsAdapterError::Parse(
        "could not locate rows/data list in RuoYi response".to_owned(),
    ))
}

/// Parses `POST /logistics/loginWz` JSON response into [`LogisticsAuthSession`].
pub fn parse_logistics_login_json(
    body: &str,
    phone_hint: Option<&str>,
) -> Result<LogisticsAuthSession, LogisticsAdapterError> {
    let root: Value = serde_json::from_str(body)?;
    check_ruoyi_status(&root)?;
    let Some(obj) = root.as_object() else {
        return Err(LogisticsAdapterError::Parse(
            "expected JSON object for loginWz response".to_owned(),
        ));
    };

    let data_obj = obj.get("data").and_then(Value::as_object);
    let token = pick_string(obj, &["token", "access_token", "adminToken", "Admin-Token"])
        .or_else(|| {
            data_obj.and_then(|d| {
                pick_string(d, &["token", "access_token", "adminToken", "Admin-Token"])
            })
        })
        .or_else(|| obj.get("data").and_then(value_as_clean_string))
        .ok_or_else(|| {
            LogisticsAdapterError::AuthFailed("loginWz response did not contain token".to_owned())
        })?;

    let phone = data_obj
        .and_then(|d| pick_string(d, &["phone", "phonenumber", "mobile", "username"]))
        .or_else(|| pick_string(obj, &["phone", "phonenumber", "mobile"]))
        .or_else(|| phone_hint.map(|p| p.trim().to_owned()));

    let user_name = data_obj
        .and_then(|d| pick_string(d, &["nickName", "userName", "name"]))
        .or_else(|| pick_string(obj, &["nickName", "userName", "name"]));

    Ok(LogisticsAuthSession {
        token,
        phone,
        user_name,
    })
}

/// Parses `GET /logistics/portal/info/getUrl` JSON response.
pub fn parse_logistics_portal_urls_json(
    body: &str,
) -> Result<Vec<LogisticsPortalLink>, LogisticsAdapterError> {
    let root: Value = serde_json::from_str(body)?;
    check_ruoyi_status(&root)?;

    let target = root
        .as_object()
        .and_then(|obj| obj.get("data").or_else(|| obj.get("rows")))
        .unwrap_or(&root);

    let mut out = Vec::new();
    match target {
        Value::Array(arr) => {
            for item in arr {
                let Some(obj) = item.as_object() else {
                    continue;
                };
                let Some(url) = pick_string(obj, &["url", "link", "href", "path"]) else {
                    continue;
                };
                let key = pick_string(obj, &["key", "code", "id", "name", "title"])
                    .unwrap_or_else(|| url.clone());
                let title = pick_string(obj, &["title", "name", "label"]);
                out.push(LogisticsPortalLink { key, title, url });
            }
        }
        Value::Object(map) => {
            for (k, v) in map {
                if let Some(url) = value_as_clean_string(v) {
                    out.push(LogisticsPortalLink {
                        key: k.clone(),
                        title: Some(k.clone()),
                        url,
                    });
                } else if let Some(inner) = v.as_object()
                    && let Some(url) = pick_string(inner, &["url", "link", "href"])
                {
                    out.push(LogisticsPortalLink {
                        key: k.clone(),
                        title: pick_string(inner, &["title", "name"]).or_else(|| Some(k.clone())),
                        url,
                    });
                }
            }
        }
        Value::String(url) if !url.trim().is_empty() => {
            out.push(LogisticsPortalLink {
                key: "portal".to_owned(),
                title: None,
                url: url.trim().to_owned(),
            });
        }
        _ => {
            return Err(LogisticsAdapterError::Parse(
                "unexpected getUrl payload format".to_owned(),
            ));
        }
    }

    Ok(out)
}

/// Parses `GET /logistics/portal/info/notice/1` JSON response.
pub fn parse_logistics_notices_json(
    body: &str,
) -> Result<Vec<LogisticsNotice>, LogisticsAdapterError> {
    let root: Value = serde_json::from_str(body)?;
    check_ruoyi_status(&root)?;
    let mut out = Vec::new();
    match extract_ruoyi_array(&root) {
        Ok((arr, _)) => {
            for item in arr {
                let Some(obj) = item.as_object() else {
                    continue;
                };
                let content = pick_string(
                    obj,
                    &[
                        "noticeContent",
                        "repairNotice",
                        "content",
                        "summary",
                        "remark",
                    ],
                );
                let title = pick_string(obj, &["noticeTitle", "title", "name"])
                    .or_else(|| content.as_ref().map(|_| "后勤公告".to_owned()));
                let Some(title) = title else {
                    continue;
                };
                let id = pick_string(obj, &["noticeId", "id"]).unwrap_or_default();
                out.push(LogisticsNotice {
                    id,
                    title,
                    content,
                    notice_type: pick_string(obj, &["noticeType", "type"]),
                    publish_time: pick_string(
                        obj,
                        &["createTime", "creDate", "publishTime", "updateTime", "time"],
                    ),
                });
            }
        }
        Err(_) => {
            // Live `/logistics/portal/info/notice/1` returns a single notice object in `data`
            // (e.g. `{ "id": "...", "repairNotice": "<p>...</p>", "creDate": "..." }`).
            let data_obj = root
                .as_object()
                .and_then(|o| o.get("data"))
                .and_then(Value::as_object)
                .ok_or_else(|| {
                    LogisticsAdapterError::Parse(
                        "could not locate rows/data list or notice object in RuoYi response"
                            .to_owned(),
                    )
                })?;
            let content = pick_string(
                data_obj,
                &[
                    "noticeContent",
                    "repairNotice",
                    "content",
                    "summary",
                    "remark",
                ],
            );
            let title = pick_string(data_obj, &["noticeTitle", "title", "name"])
                .or_else(|| content.as_ref().map(|_| "后勤公告".to_owned()));
            if let Some(title) = title {
                out.push(LogisticsNotice {
                    id: pick_string(data_obj, &["noticeId", "id"]).unwrap_or_default(),
                    title,
                    content,
                    notice_type: pick_string(data_obj, &["noticeType", "type"]),
                    publish_time: pick_string(
                        data_obj,
                        &["createTime", "creDate", "publishTime", "updateTime", "time"],
                    ),
                });
            }
        }
    }
    Ok(out)
}

/// Parses `GET /logistics/repair/app/list` or `/logistics/repair/app/order` JSON response.
pub fn parse_logistics_repair_page_json(
    body: &str,
) -> Result<LogisticsRepairPage, LogisticsAdapterError> {
    let root: Value = serde_json::from_str(body)?;
    let (arr, total_opt) = extract_ruoyi_array(&root)?;
    let mut items = Vec::with_capacity(arr.len());
    for item in arr {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let id = pick_string(obj, &["id", "repairId", "orderId", "orderNo"]).unwrap_or_default();
        let order_no = pick_string(obj, &["orderNo", "repairNo", "code"]);
        let title = pick_string(obj, &["title", "repairContent", "content", "projectName", "itemName"]);
        if id.is_empty() && order_no.is_none() && title.is_none() {
            continue;
        }
        items.push(LogisticsRepairOrder {
            id,
            order_no,
            title,
            category: pick_string(obj, &["categoryName", "repairType", "typeName", "category"]),
            location: pick_string(obj, &["address", "location", "repairAddress", "areaName"]),
            status: pick_string(obj, &["statusName", "status", "state", "orderStatus"]),
            created_at: pick_string(obj, &["createTime", "createdAt", "submitTime"]),
            updated_at: pick_string(obj, &["updateTime", "updatedAt"]),
        });
    }
    let total = total_opt.unwrap_or(items.len() as u64);
    Ok(LogisticsRepairPage { total, items })
}

/// Parses `GET /logistics/repair/app/info/{id}` JSON response.
pub fn parse_logistics_repair_detail_json(
    body: &str,
    requested_id: &str,
) -> Result<LogisticsRepairDetail, LogisticsAdapterError> {
    let root: Value = serde_json::from_str(body)?;
    check_ruoyi_status(&root)?;
    let obj = root
        .as_object()
        .and_then(|top| top.get("data").and_then(Value::as_object).or(Some(top)))
        .ok_or_else(|| {
            LogisticsAdapterError::Parse("expected JSON object for repair detail".to_owned())
        })?;

    let id = pick_string(obj, &["id", "repairId", "orderId"])
        .unwrap_or_else(|| requested_id.trim().to_owned());

    Ok(LogisticsRepairDetail {
        id,
        order_no: pick_string(obj, &["orderNo", "repairNo", "code"]),
        title: pick_string(obj, &["title", "projectName", "itemName"]),
        description: pick_string(obj, &["repairContent", "description", "content", "detail"]),
        category: pick_string(obj, &["categoryName", "repairType", "typeName", "category"]),
        location: pick_string(obj, &["address", "location", "repairAddress", "areaName"]),
        status: pick_string(obj, &["statusName", "status", "state", "orderStatus"]),
        contact_phone: pick_string(obj, &["phone", "contactPhone", "tel", "phonenumber"]),
        assignee: pick_string(obj, &["workerName", "assignee", "repairUser", "handlerName"]),
        created_at: pick_string(obj, &["createTime", "createdAt", "submitTime"]),
        completed_at: pick_string(obj, &["finishTime", "completeTime", "completedAt"]),
        remark: pick_string(obj, &["remark", "comment", "evaluateContent"]),
    })
}

/// Parses `GET /logistics/restaurant/app/list` JSON response.
pub fn parse_logistics_restaurants_json(
    body: &str,
) -> Result<Vec<LogisticsRestaurant>, LogisticsAdapterError> {
    let root: Value = serde_json::from_str(body)?;
    let (arr, _) = extract_ruoyi_array(&root)?;
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let Some(name) = pick_string(obj, &["name", "restaurantName", "placeName", "title"]) else {
            continue;
        };
        let id = pick_string(obj, &["id", "restaurantId", "placeId"]).unwrap_or_default();
        out.push(LogisticsRestaurant {
            id,
            name,
            location: pick_string(obj, &["address", "location", "areaName"]),
            phone: pick_string(obj, &["phone", "tel", "contactPhone"]),
            open_hours: pick_string(obj, &["openHours", "businessHours", "openTime"]),
            status: pick_string(obj, &["statusName", "status", "state"]),
            image_url: pick_string(obj, &["imageUrl", "imgUrl", "cover", "pic"]),
        });
    }
    Ok(out)
}

/// Parses `GET /logistics/restaurant/app/ruleList` JSON response.
pub fn parse_logistics_dining_rules_json(
    body: &str,
) -> Result<Vec<LogisticsDiningRule>, LogisticsAdapterError> {
    let root: Value = serde_json::from_str(body)?;
    let (arr, _) = extract_ruoyi_array(&root)?;
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let Some(title) = pick_string(obj, &["title", "ruleName", "name"]) else {
            continue;
        };
        let id = pick_string(obj, &["id", "ruleId"]).unwrap_or_default();
        out.push(LogisticsDiningRule {
            id,
            title,
            content: pick_string(obj, &["content", "ruleContent", "description", "remark"]),
            meal_type: pick_string(obj, &["mealType", "period", "type"]),
        });
    }
    Ok(out)
}

/// Parses `GET /logistics/restaurant/app/orderNum` JSON response.
pub fn parse_logistics_dining_order_count_json(
    body: &str,
) -> Result<LogisticsDiningOrderCount, LogisticsAdapterError> {
    let root: Value = serde_json::from_str(body)?;
    check_ruoyi_status(&root)?;

    if let Some(total) = value_as_u64(&root) {
        return Ok(LogisticsDiningOrderCount {
            total,
            active: None,
            completed: None,
        });
    }

    let Some(obj) = root.as_object() else {
        return Err(LogisticsAdapterError::Parse(
            "expected number or object for dining orderNum".to_owned(),
        ));
    };

    if let Some(data) = obj.get("data") {
        if let Some(total) = value_as_u64(data) {
            return Ok(LogisticsDiningOrderCount {
                total,
                active: None,
                completed: None,
            });
        }
        if let Some(inner) = data.as_object() {
            let total = pick_u64(inner, &["total", "orderNum", "count", "allNum"])
                .ok_or_else(|| {
                    LogisticsAdapterError::Parse("missing total in dining orderNum data".to_owned())
                })?;
            return Ok(LogisticsDiningOrderCount {
                total,
                active: pick_u64(inner, &["active", "ongoingNum", "waitNum"]),
                completed: pick_u64(inner, &["completed", "finishNum", "doneNum"]),
            });
        }
    }

    let total = pick_u64(obj, &["total", "orderNum", "count", "allNum"])
        .ok_or_else(|| LogisticsAdapterError::Parse("missing dining order count".to_owned()))?;
    Ok(LogisticsDiningOrderCount {
        total,
        active: pick_u64(obj, &["active", "ongoingNum", "waitNum"]),
        completed: pick_u64(obj, &["completed", "finishNum", "doneNum"]),
    })
}

/// Parses `GET /logistics/place/app/orderList` JSON response.
pub fn parse_logistics_dining_orders_json(
    body: &str,
) -> Result<Vec<LogisticsDiningOrder>, LogisticsAdapterError> {
    let root: Value = serde_json::from_str(body)?;
    let (arr, _) = extract_ruoyi_array(&root)?;
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let id = pick_string(obj, &["id", "orderId", "orderNo"]).unwrap_or_default();
        let order_no = pick_string(obj, &["orderNo", "code"]);
        let restaurant_name = pick_string(obj, &["restaurantName", "placeName", "hallName", "name"]);
        if id.is_empty() && order_no.is_none() && restaurant_name.is_none() {
            continue;
        }
        let guest_count = pick_u64(obj, &["guestCount", "personNum", "peopleNum", "num"])
            .and_then(|v| u32::try_from(v).ok());
        out.push(LogisticsDiningOrder {
            id,
            order_no,
            restaurant_name,
            meal_date: pick_string(obj, &["mealDate", "orderDate", "reserveDate", "useDate"]),
            meal_period: pick_string(obj, &["mealPeriod", "mealType", "timeSlot"]),
            guest_count,
            status: pick_string(obj, &["statusName", "status", "orderStatus"]),
            created_at: pick_string(obj, &["createTime", "createdAt"]),
        });
    }
    Ok(out)
}

/// Parses `GET /logistics/roomapp/app/queryHotelInfoListApp` JSON response.
pub fn parse_logistics_hotels_json(
    body: &str,
) -> Result<Vec<LogisticsHotelInfo>, LogisticsAdapterError> {
    let root: Value = serde_json::from_str(body)?;
    let (arr, _) = extract_ruoyi_array(&root)?;
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let Some(name) = pick_string(obj, &["hotelName", "name", "title"]) else {
            continue;
        };
        let id = pick_string(obj, &["id", "hotelId", "hotelCode"]).unwrap_or_default();
        out.push(LogisticsHotelInfo {
            id,
            name,
            address: pick_string(obj, &["address", "hotelAddress", "location"]),
            phone: pick_string(obj, &["phone", "tel", "contactPhone"]),
            description: pick_string(obj, &["description", "intro", "remark"]),
            min_price: pick_string(obj, &["minPrice", "price", "lowPrice"]),
            image_url: pick_string(obj, &["imageUrl", "imgUrl", "cover", "pic"]),
        });
    }
    Ok(out)
}

/// Parses `GET /logistics/roomOrders/queryOrdersMasterListUser` JSON response.
pub fn parse_logistics_hotel_orders_json(
    body: &str,
) -> Result<Vec<LogisticsHotelOrder>, LogisticsAdapterError> {
    let root: Value = serde_json::from_str(body)?;
    let (arr, _) = extract_ruoyi_array(&root)?;
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let id = pick_string(obj, &["id", "orderId", "orderMasterId", "orderNo"]).unwrap_or_default();
        let order_no = pick_string(obj, &["orderNo", "orderCode"]);
        let hotel_name = pick_string(obj, &["hotelName", "name"]);
        if id.is_empty() && order_no.is_none() && hotel_name.is_none() {
            continue;
        }
        out.push(LogisticsHotelOrder {
            id,
            order_no,
            hotel_name,
            room_type: pick_string(obj, &["roomTypeName", "roomType", "roomName"]),
            check_in_date: pick_string(obj, &["checkInDate", "arrivalDate", "startDate"]),
            check_out_date: pick_string(obj, &["checkOutDate", "departureDate", "endDate"]),
            total_price: pick_string(obj, &["totalPrice", "orderAmount", "price", "amount"]),
            status: pick_string(obj, &["statusName", "status", "orderStatus"]),
            created_at: pick_string(obj, &["createTime", "createdAt"]),
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_public_portal_urls_and_notices() {
        let url_fixture = r#"{
            "code": 200,
            "data": {
                "repairUrl": "https://93001.tsinghua.edu.cn/#/repair",
                "diningUrl": "https://93001.tsinghua.edu.cn/#/restaurant"
            }
        }"#;
        let links = parse_logistics_portal_urls_json(url_fixture).expect("should parse portal urls");
        assert_eq!(links.len(), 2);

        let notice_fixture = r#"{
            "code": 200,
            "rows": [
                {
                    "noticeId": 101,
                    "noticeTitle": "寒假期间物业报修服务安排",
                    "noticeContent": "24小时值班电话62793001",
                    "noticeType": "1",
                    "createTime": "2026-01-10 09:00:00"
                }
            ]
        }"#;
        let notices = parse_logistics_notices_json(notice_fixture).expect("should parse notices");
        assert_eq!(notices.len(), 1);
        assert_eq!(notices[0].id, "101");
        assert_eq!(notices[0].title, "寒假期间物业报修服务安排");
    }

    #[test]
    fn parses_login_token_and_redacts_debug() {
        let login_fixture = r#"{
            "code": 200,
            "msg": "操作成功",
            "token": "eyJhbGciOiJIUzUxMiJ9.secret.sig",
            "data": {
                "nickName": "张三",
                "phonenumber": "13800138000"
            }
        }"#;
        let session = parse_logistics_login_json(login_fixture, None).expect("should parse login");
        assert_eq!(session.token, "eyJhbGciOiJIUzUxMiJ9.secret.sig");
        assert_eq!(session.user_name.as_deref(), Some("张三"));
        let debug_out = format!("{session:?}");
        assert!(!debug_out.contains("secret.sig"));
        assert!(debug_out.contains("<redacted>"));
    }

    #[test]
    fn parses_repair_list_and_detail() {
        let list_fixture = r#"{
            "code": 200,
            "total": 2,
            "rows": [
                {
                    "id": "R-202601",
                    "orderNo": "BX20260115001",
                    "repairContent": "宿舍照明灯管故障",
                    "categoryName": "强电维修",
                    "repairAddress": "紫荆公寓5号楼302",
                    "statusName": "已完工",
                    "createTime": "2026-01-15 14:20:00"
                }
            ]
        }"#;
        let page = parse_logistics_repair_page_json(list_fixture).expect("should parse repair page");
        assert_eq!(page.total, 2);
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].order_no.as_deref(), Some("BX20260115001"));

        let detail_fixture = r#"{
            "code": 200,
            "data": {
                "id": "R-202601",
                "orderNo": "BX20260115001",
                "title": "照明维修",
                "repairContent": "宿舍照明灯管故障",
                "categoryName": "强电维修",
                "repairAddress": "紫荆公寓5号楼302",
                "statusName": "已完工",
                "contactPhone": "13800138000",
                "workerName": "李师傅",
                "createTime": "2026-01-15 14:20:00",
                "finishTime": "2026-01-15 16:00:00"
            }
        }"#;
        let detail = parse_logistics_repair_detail_json(detail_fixture, "R-202601")
            .expect("should parse repair detail");
        assert_eq!(detail.assignee.as_deref(), Some("李师傅"));
        assert_eq!(detail.completed_at.as_deref(), Some("2026-01-15 16:00:00"));
    }

    #[test]
    fn parses_dining_endpoints() {
        let rest_fixture = r#"{
            "code": 200,
            "rows": [
                {
                    "id": "D1",
                    "restaurantName": "熙春园餐厅",
                    "address": "清华大学近春园西侧",
                    "phone": "62782000",
                    "openHours": "11:00-13:30, 17:00-20:30",
                    "status": "营业中"
                }
            ]
        }"#;
        let restaurants =
            parse_logistics_restaurants_json(rest_fixture).expect("should parse restaurants");
        assert_eq!(restaurants.len(), 1);
        assert_eq!(restaurants[0].name, "熙春园餐厅");

        let rule_fixture = r#"{
            "code": 200,
            "data": [
                {"id": "1", "ruleName": "提前预订规则", "ruleContent": "需提前1天预约", "mealType": "午餐"}
            ]
        }"#;
        let rules = parse_logistics_dining_rules_json(rule_fixture).expect("should parse rules");
        assert_eq!(rules.len(), 1);
        assert_eq!(rules[0].title, "提前预订规则");

        let count_fixture = r#"{"code": 200, "data": {"total": 5, "ongoingNum": 1, "finishNum": 4}}"#;
        let count = parse_logistics_dining_order_count_json(count_fixture)
            .expect("should parse dining count");
        assert_eq!(count.total, 5);
        assert_eq!(count.active, Some(1));
        assert_eq!(count.completed, Some(4));

        let order_fixture = r#"{
            "code": 200,
            "rows": [
                {
                    "id": "O88",
                    "orderNo": "CY2026020101",
                    "restaurantName": "熙春园餐厅",
                    "mealDate": "2026-02-01",
                    "mealPeriod": "晚餐",
                    "personNum": 6,
                    "statusName": "已确认"
                }
            ]
        }"#;
        let orders =
            parse_logistics_dining_orders_json(order_fixture).expect("should parse dining orders");
        assert_eq!(orders.len(), 1);
        assert_eq!(orders[0].guest_count, Some(6));
    }

    #[test]
    fn parses_hotel_endpoints_and_401_auth_error() {
        let hotel_fixture = r#"{
            "code": 200,
            "data": [
                {
                    "hotelId": "H1",
                    "hotelName": "清华大学甲所宾馆",
                    "hotelAddress": "清华园内工字厅西侧",
                    "phone": "62783166",
                    "minPrice": "480"
                }
            ]
        }"#;
        let hotels = parse_logistics_hotels_json(hotel_fixture).expect("should parse hotels");
        assert_eq!(hotels.len(), 1);
        assert_eq!(hotels[0].name, "清华大学甲所宾馆");
        assert_eq!(hotels[0].min_price.as_deref(), Some("480"));

        let order_fixture = r#"{
            "code": 200,
            "rows": [
                {
                    "orderMasterId": "HO100",
                    "orderNo": "KF2026030101",
                    "hotelName": "清华大学甲所宾馆",
                    "roomTypeName": "标准间",
                    "checkInDate": "2026-03-01",
                    "checkOutDate": "2026-03-03",
                    "totalPrice": "960.00",
                    "statusName": "已预订"
                }
            ]
        }"#;
        let orders =
            parse_logistics_hotel_orders_json(order_fixture).expect("should parse hotel orders");
        assert_eq!(orders.len(), 1);
        assert_eq!(orders[0].room_type.as_deref(), Some("标准间"));

        let unauth_fixture = r#"{"code": 401, "msg": "认证失败，无法访问系统资源"}"#;
        let err = parse_logistics_hotel_orders_json(unauth_fixture)
            .expect_err("should map RuoYi 401 to AuthFailed");
        assert!(matches!(err, LogisticsAdapterError::AuthFailed(_)));
    }

    #[test]
    fn exposes_write_webview_constants() {
        assert!(LOGISTICS_REPAIR_SUBMIT_WEBVIEW_URL.starts_with(DEFAULT_LOGISTICS_BASE_URL));
        assert!(LOGISTICS_DINING_ORDER_WEBVIEW_URL.starts_with(DEFAULT_LOGISTICS_BASE_URL));
        assert!(LOGISTICS_HOTEL_BOOKING_WEBVIEW_URL.starts_with(DEFAULT_LOGISTICS_BASE_URL));
    }
}
