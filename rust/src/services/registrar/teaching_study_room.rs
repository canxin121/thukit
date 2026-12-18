//! Native backend adapter for Tsinghua Teaching Building Study Room Reservation
//! (`https://jxlytj.tsinghua.edu.cn`, `/site` protocol family).
//!
//! Shares the same `/site` API protocol family as Tsinghua Sports Venues:
//! - CAS `/0` application `bb12822e26db8e02277789b4df8fb30f/0` (2FA-exempt)
//! - `GET  /site/api/cas/list` & `GET /site/api/cas/token`
//! - `GET  /site/api/site/scene/list`
//! - `GET  /site/api/site/choose`
//! - `GET  /site/api/reserve/current/page`
//! - `GET  /site/api/reserve/reserveRecord`
//! - `GET  /site/api/reserve/historyRecord`
//! - `POST /site/api/reserve/addReserve`
//! - `POST /site/api/reserve/cancelReserve`

use std::fmt;

use reqwest::{
    StatusCode, Url,
    header::{ACCEPT, CONTENT_TYPE},
};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::transport::{CampusHttpTransport, TransportError};

/// Default origin for the Teaching Building Study Room system.
pub const DEFAULT_TEACHING_STUDY_ROOM_BASE_URL: &str = "https://jxlytj.tsinghua.edu.cn";

/// Path prefix for the `/site` API family on `jxlytj.tsinghua.edu.cn`.
pub const TEACHING_STUDY_ROOM_API_PREFIX: &str = "/site";

/// CAS `/0` application identifier (exempt from 2FA).
pub const TEACHING_STUDY_ROOM_CAS_APP_ID: &str = "bb12822e26db8e02277789b4df8fb30f/0";

/// Default CAS login entry URL when `/site/api/cas/list` does not return one.
pub const TEACHING_STUDY_ROOM_FALLBACK_CAS_URL: &str =
    "https://id.tsinghua.edu.cn/do/off/ui/auth/login/form/bb12822e26db8e02277789b4df8fb30f/0";

const DEFAULT_SLOT_STEP_MINUTES: u32 = 60;
const MAX_RESPONSE_BYTES: usize = 4 * 1024 * 1024;

#[derive(Debug, Error)]
pub enum TeachingStudyRoomError {
    #[error("invalid teaching study room base URL")]
    InvalidBaseUrl,

    #[error("invalid teaching study room argument: {0}")]
    InvalidInput(&'static str),

    #[error("teaching study room session expired or requires login")]
    SessionExpired,

    #[error("teaching study room transport failed")]
    Transport(#[source] TransportError),

    #[error("teaching study room returned HTTP {status}")]
    HttpStatus { status: StatusCode },

    #[error("teaching study room response was invalid: {0}")]
    InvalidResponse(&'static str),

    #[error("teaching study room refused request: {0}")]
    UpstreamRefused(String),
}

impl TeachingStudyRoomError {
    pub fn is_session_expired(&self) -> bool {
        matches!(self, Self::SessionExpired)
    }
}

/// One scene / building group returned by `/site/api/site/scene/list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TeachingStudyRoomScene {
    pub uuid: String,
    pub name: String,
    pub campus: Option<String>,
    pub building: Option<String>,
    pub site_type: Option<String>,
    pub open_time: Option<String>,
    pub description: Option<String>,
}

/// One time slot for a teaching building study room.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TeachingStudyRoomSlot {
    pub start_time: String,
    pub end_time: String,
    pub time_session: String,
    pub available: bool,
    pub status: String,
}

/// One teaching building study room with optional daily availability slots.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TeachingStudyRoomItem {
    pub uuid: String,
    pub scene_uuid: String,
    pub name: String,
    pub building: Option<String>,
    pub floor: Option<String>,
    pub capacity: Option<u32>,
    pub equipment: Option<String>,
    pub open_status: String,
    pub reserve_status: String,
    pub open_time: Option<String>,
    pub slots: Vec<TeachingStudyRoomSlot>,
}

/// One personal reservation or historical reservation record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TeachingStudyRoomReservation {
    pub uuid: String,
    pub order_no: Option<String>,
    pub scene_name: String,
    pub site_name: String,
    pub reserve_date: String,
    pub start_time: String,
    pub end_time: String,
    pub status: String,
    pub status_name: String,
    pub can_cancel: bool,
    pub remark: Option<String>,
}

/// Request payload for `POST /site/api/reserve/addReserve`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TeachingStudyRoomAddReserveRequest {
    pub scene_uuid: String,
    pub site_uuid: String,
    pub reserve_date: String,
    pub start_time: String,
    pub end_time: String,
    pub title: String,
    pub member_ids: Vec<String>,
    pub remark: Option<String>,
}

/// Receipt for `addReserve` or `cancelReserve`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TeachingStudyRoomWriteReceipt {
    pub accepted: bool,
    pub order_uuid: Option<String>,
    pub message: String,
}

#[derive(Clone)]
pub struct TeachingStudyRoomAdapter {
    base_url: Url,
    transport: CampusHttpTransport,
    token: Option<String>,
    cookie_session_established: bool,
}

impl fmt::Debug for TeachingStudyRoomAdapter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TeachingStudyRoomAdapter")
            .field("base_url", &self.base_url.as_str())
            .field("has_token", &self.token.is_some())
            .field("cookie_session_established", &self.cookie_session_established)
            .finish()
    }
}

impl TeachingStudyRoomAdapter {
    pub fn try_with_transport(
        base_url: Url,
        transport: CampusHttpTransport,
    ) -> Result<Self, TeachingStudyRoomError> {
        if !matches!(base_url.scheme(), "http" | "https") || base_url.host_str().is_none() {
            return Err(TeachingStudyRoomError::InvalidBaseUrl);
        }
        Ok(Self {
            base_url,
            transport,
            token: None,
            cookie_session_established: false,
        })
    }

    pub fn default_with_transport(
        transport: CampusHttpTransport,
    ) -> Result<Self, TeachingStudyRoomError> {
        let base_url = Url::parse(DEFAULT_TEACHING_STUDY_ROOM_BASE_URL)
            .map_err(|_| TeachingStudyRoomError::InvalidBaseUrl)?;
        Self::try_with_transport(base_url, transport)
    }

    pub fn base_url(&self) -> &Url {
        &self.base_url
    }

    pub fn set_token(&mut self, token: String) {
        let trimmed = token.trim();
        if trimmed.is_empty() {
            self.token = None;
        } else {
            self.token = Some(trimmed.to_owned());
            self.cookie_session_established = false;
        }
    }

    pub fn mark_cookie_session_ready(&mut self) {
        self.cookie_session_established = true;
    }

    pub fn clear_token(&mut self) {
        self.token = None;
        self.cookie_session_established = false;
    }

    pub fn has_token(&self) -> bool {
        self.token.is_some()
    }

    pub fn is_session_ready(&self) -> bool {
        self.token.is_some() || self.cookie_session_established
    }

    pub fn token(&self) -> Option<&str> {
        self.token.as_deref()
    }

    fn endpoint(&self, api_path: &str) -> Result<Url, TeachingStudyRoomError> {
        let mut base = self.base_url.clone();
        if !base.path().ends_with('/') {
            let mut path = base.path().to_owned();
            path.push('/');
            base.set_path(&path);
        }
        let trimmed = api_path.trim_start_matches('/');
        let rel = if trimmed.starts_with("site/") {
            trimmed.to_owned()
        } else {
            format!(
                "{}/{trimmed}",
                TEACHING_STUDY_ROOM_API_PREFIX.trim_start_matches('/')
            )
        };
        base.join(&rel)
            .map_err(|_| TeachingStudyRoomError::InvalidBaseUrl)
    }

    /// Queries `/site/cas/address/list` (signed `/site` protocol, same family as
    /// Tsinghua Sports Venues) for the CAS login URL, falling back to
    /// `/site/api/cas/list` and then the verified `/0` CAS application URL.
    pub async fn fetch_cas_login_url(&self) -> Result<Url, TeachingStudyRoomError> {
        if let Ok(mut url) = self.endpoint("/cas/address/list") {
            crate::sports_read::append_venue_sign_query(&mut url);
            url.query_pairs_mut()
                .append_pair("redirectUrl", "https://jxlytj.tsinghua.edu.cn/login.html")
                .append_pair("queryParam", "typeCode=1");
            let req = self
                .transport
                .client()
                .get(url)
                .header(ACCEPT, "application/json, text/plain, */*");
            if let Ok(resp) = self.transport.send(req).await {
                if resp.status().is_success() {
                    if let Ok(body) = crate::telemetry::timing::read_text(resp).await {
                        if let Ok(json) = serde_json::from_str::<serde_json::Value>(&body) {
                            if let Some(found) = extract_cas_login_url(&json) {
                                if let Ok(parsed) = Url::parse(&found) {
                                    return Ok(parsed);
                                }
                            }
                        }
                    }
                }
            }
        }
        if let Ok(mut url) = self.endpoint("/api/cas/list") {
            crate::sports_read::append_venue_sign_query(&mut url);
            let req = self
                .transport
                .client()
                .get(url)
                .header(ACCEPT, "application/json, text/plain, */*");
            if let Ok(resp) = self.transport.send(req).await {
                if resp.status().is_success() {
                    if let Ok(body) = crate::telemetry::timing::read_text(resp).await {
                        if let Ok(json) = serde_json::from_str::<serde_json::Value>(&body) {
                            if let Some(found) = extract_cas_login_url(&json) {
                                if let Ok(parsed) = Url::parse(&found) {
                                    return Ok(parsed);
                                }
                            }
                        }
                    }
                }
            }
        }
        Url::parse(TEACHING_STUDY_ROOM_FALLBACK_CAS_URL)
            .map_err(|_| TeachingStudyRoomError::InvalidBaseUrl)
    }

    /// Exchanges CAS `uniToken` (+ optional `extInfo`) for a bearer/session token
    /// via signed `POST /site/cas/token`.
    pub async fn exchange_cas_token(
        &self,
        uni_token: &str,
        ext_info: &str,
    ) -> Result<String, TeachingStudyRoomError> {
        let mut url = self.endpoint("/cas/token")?;
        crate::sports_read::append_venue_sign_query(&mut url);
        let payload = serde_json::json!({
            "platForm": "CAS",
            "client": "PC",
            "token": uni_token,
            "extInfo": ext_info,
        });
        let req = self
            .transport
            .client()
            .post(url)
            .header(ACCEPT, "application/json, text/plain, */*")
            .header(CONTENT_TYPE, "application/json")
            .json(&payload);
        let resp = self
            .transport
            .send(req)
            .await
            .map_err(|e| TeachingStudyRoomError::Transport(TransportError::Request(e)))?;
        let status = resp.status();
        let body = crate::telemetry::timing::read_text(resp)
            .await
            .map_err(|e| TeachingStudyRoomError::Transport(TransportError::Decode(e)))?;
        if !status.is_success() {
            return Err(TeachingStudyRoomError::HttpStatus { status });
        }
        let json: serde_json::Value = serde_json::from_str(&body)
            .map_err(|_| TeachingStudyRoomError::InvalidResponse("cas token not json"))?;
        check_api_envelope(&json)?;
        extract_token_from_json(&json)
            .ok_or(TeachingStudyRoomError::InvalidResponse("cas token missing"))
    }

    async fn get_json(
        &self,
        api_path: &str,
        query: &[(&str, &str)],
    ) -> Result<serde_json::Value, TeachingStudyRoomError> {
        let mut url = self.endpoint(api_path)?;
        crate::sports_read::append_venue_sign_query(&mut url);
        if !query.is_empty() {
            let mut pairs = url.query_pairs_mut();
            for (k, v) in query {
                if !v.is_empty() {
                    pairs.append_pair(k, v);
                }
            }
        }
        let mut req = self
            .transport
            .client()
            .get(url)
            .header(ACCEPT, "application/json, text/plain, */*");
        if let Some(token) = &self.token {
            req = req
                .header("Authorization", format!("Bearer {token}"))
                .header("token", token.as_str());
        }
        let resp = self
            .transport
            .send(req)
            .await
            .map_err(|e| TeachingStudyRoomError::Transport(TransportError::Request(e)))?;
        self.decode_json_response(resp).await
    }

    async fn post_json(
        &self,
        api_path: &str,
        payload: &serde_json::Value,
    ) -> Result<serde_json::Value, TeachingStudyRoomError> {
        let mut url = self.endpoint(api_path)?;
        crate::sports_read::append_venue_sign_query(&mut url);
        let mut req = self
            .transport
            .client()
            .post(url)
            .header(ACCEPT, "application/json, text/plain, */*")
            .header(CONTENT_TYPE, "application/json")
            .json(payload);
        if let Some(token) = &self.token {
            req = req
                .header("Authorization", format!("Bearer {token}"))
                .header("token", token.as_str());
        }
        let resp = self
            .transport
            .send(req)
            .await
            .map_err(|e| TeachingStudyRoomError::Transport(TransportError::Request(e)))?;
        self.decode_json_response(resp).await
    }

    async fn decode_json_response(
        &self,
        resp: reqwest::Response,
    ) -> Result<serde_json::Value, TeachingStudyRoomError> {
        let status = resp.status();
        let final_url = resp.url().clone();
        if status == StatusCode::UNAUTHORIZED
            || status == StatusCode::FORBIDDEN
            || final_url.host_str() == Some("id.tsinghua.edu.cn")
        {
            return Err(TeachingStudyRoomError::SessionExpired);
        }
        let body = crate::telemetry::timing::read_text(resp)
            .await
            .map_err(|e| TeachingStudyRoomError::Transport(TransportError::Decode(e)))?;
        if body.len() > MAX_RESPONSE_BYTES {
            return Err(TeachingStudyRoomError::InvalidResponse("response too large"));
        }
        if !status.is_success() {
            return Err(TeachingStudyRoomError::HttpStatus { status });
        }
        let trimmed = body.strip_prefix('\u{feff}').unwrap_or(&body).trim();
        if trimmed.starts_with('<') {
            return Err(TeachingStudyRoomError::SessionExpired);
        }
        let json: serde_json::Value = serde_json::from_str(trimmed)
            .map_err(|_| TeachingStudyRoomError::InvalidResponse("response is not json"))?;
        check_api_envelope(&json)?;
        Ok(json)
    }

    /// Reads scenes / building groups (`GET /site/api/site/scene/list`).
    pub async fn read_scenes(
        &self,
    ) -> Result<Vec<TeachingStudyRoomScene>, TeachingStudyRoomError> {
        let json = self.get_json("/api/site/scene/list", &[]).await?;
        Ok(parse_scenes_json(&json))
    }

    /// Reads selectable rooms/sites for a scene (`/site/api/site/choose`),
    /// falling back to `POST /site/api/reserve/current/page` if `/api/site/choose`
    /// is unsupported or rejects the request on the deployed `/site` backend.
    pub async fn read_choose_sites(
        &self,
        scene_uuid: &str,
    ) -> Result<Vec<TeachingStudyRoomItem>, TeachingStudyRoomError> {
        let scene_uuid = scene_uuid.trim();
        let payload = if scene_uuid.is_empty() {
            serde_json::json!({})
        } else {
            serde_json::json!({ "sceneUuid": scene_uuid })
        };
        match self.post_json("/api/site/choose", &payload).await {
            Ok(json) => return Ok(parse_choose_sites_json(&json, scene_uuid)),
            Err(e) if e.is_session_expired() => return Err(e),
            Err(_) => {}
        }
        let query: Vec<(&str, &str)> = if scene_uuid.is_empty() {
            Vec::new()
        } else {
            vec![("sceneUuid", scene_uuid)]
        };
        match self.get_json("/api/site/choose", &query).await {
            Ok(json) => Ok(parse_choose_sites_json(&json, scene_uuid)),
            Err(e) if e.is_session_expired() => Err(e),
            Err(_) => {
                let today = chrono::Local::now().format("%Y-%m-%d").to_string();
                self.read_availability(scene_uuid, &today, 1, 100).await
            }
        }
    }

    /// Reads daily room availability and time slots.
    ///
    /// For Beijing today, queries `POST /site/api/reserve/current/page` with
    /// `"resvKind": "CURRENT_RESERVE"`. For future dates, uses
    /// `"resvKind": "PERIOD_RESERVE"` (with `reserveStartDate`/`reserveEndDate`)
    /// and reconciles per-room future-date slots via
    /// `POST /site/api/reserve/current/period` so future queries never silently
    /// return today's occupancy.
    pub async fn read_availability(
        &self,
        scene_uuid: &str,
        date: &str,
        page_num: u32,
        page_size: u32,
    ) -> Result<Vec<TeachingStudyRoomItem>, TeachingStudyRoomError> {
        let scene_uuid = scene_uuid.trim();
        let date = date.trim();
        if date.is_empty() || date.chars().any(char::is_control) {
            return Err(TeachingStudyRoomError::InvalidInput("date must not be empty"));
        }
        let today = campus_today_iso();
        let is_future = is_future_date_relative_to(date, &today);
        let payload = build_availability_page_payload(
            scene_uuid,
            date,
            is_future,
            page_num,
            page_size,
        );
        let json = match self.post_json("/api/reserve/current/page", &payload).await {
            Ok(val) => {
                if is_future && extract_data_array(&val).is_empty() {
                    let catalog_payload = build_availability_page_payload(
                        scene_uuid,
                        date,
                        false,
                        page_num,
                        page_size,
                    );
                    self.post_json("/api/reserve/current/page", &catalog_payload)
                        .await
                        .unwrap_or(val)
                } else {
                    val
                }
            }
            Err(e) if is_future && !e.is_session_expired() => {
                let catalog_payload = build_availability_page_payload(
                    scene_uuid,
                    date,
                    false,
                    page_num,
                    page_size,
                );
                self.post_json("/api/reserve/current/page", &catalog_payload)
                    .await?
            }
            Err(e) => return Err(e),
        };

        let mut rooms = parse_availability_page_json(&json, scene_uuid);
        if !is_future || rooms.is_empty() {
            return Ok(rooms);
        }

        // Check whether `/api/reserve/current/page` already returned entries
        // explicitly stamped with `date`; if not, query `/api/reserve/current/period`
        // per room (capped to keep latency bounded) to get true future-date slots.
        let raw_items = extract_data_array(&json);
        let max_period_probes = (page_size.clamp(1, 20) as usize).min(rooms.len());
        for (idx, room) in rooms.iter_mut().take(max_period_probes).enumerate() {
            let raw_item = raw_items.get(idx).copied();
            let already_for_date = raw_item
                .and_then(|item| opt_str(item, &["currentDate", "reserveDate", "date"]))
                .is_some_and(|d| d == date);
            if already_for_date {
                continue;
            }
            let site_type = raw_item
                .and_then(|item| opt_str(item, &["siteType", "relatedType"]))
                .unwrap_or_else(|| "DEV".to_owned());
            let target_scene = if room.scene_uuid.trim().is_empty() {
                scene_uuid
            } else {
                room.scene_uuid.as_str()
            };
            if let Ok(Some((open_status, reserve_status, slots))) = self
                .read_period_availability(
                    target_scene,
                    &room.uuid,
                    &site_type,
                    date,
                    date,
                    "07:00",
                    "23:00",
                )
                .await
            {
                room.open_status = open_status;
                room.reserve_status = reserve_status;
                room.slots = slots;
            }
        }
        Ok(rooms)
    }

    /// Reads future-date period availability for a specific study room via
    /// `POST /site/api/reserve/current/period` (`resvKind: "PERIOD_RESERVE"`).
    pub async fn read_period_availability(
        &self,
        scene_uuid: &str,
        site_uuid: &str,
        site_type: &str,
        start_date: &str,
        end_date: &str,
        start_time: &str,
        end_time: &str,
    ) -> Result<Option<(String, String, Vec<TeachingStudyRoomSlot>)>, TeachingStudyRoomError> {
        let payload = build_period_availability_payload(
            scene_uuid,
            site_uuid,
            site_type,
            start_date,
            end_date,
            start_time,
            end_time,
        );
        let json = self
            .post_json("/api/reserve/current/period", &payload)
            .await?;
        Ok(parse_period_availability_json(&json, start_date.trim()))
    }

    /// Reads current / active personal reservations (`POST /site/api/reserve/reserveRecord`).
    pub async fn read_my_reservations(
        &self,
        page_num: u32,
        page_size: u32,
    ) -> Result<Vec<TeachingStudyRoomReservation>, TeachingStudyRoomError> {
        let payload = serde_json::json!({
            "pageNum": page_num.max(1),
            "pageSize": page_size.clamp(1, 100),
            "containsActivity": false,
        });
        let json = self
            .post_json("/api/reserve/reserveRecord", &payload)
            .await?;
        Ok(parse_reservations_json(&json, true))
    }

    /// Reads historical personal reservations (`POST /site/api/reserve/historyRecord`).
    pub async fn read_history_reservations(
        &self,
        year: &str,
        start_date: &str,
        end_date: &str,
        page_num: u32,
        page_size: u32,
    ) -> Result<Vec<TeachingStudyRoomReservation>, TeachingStudyRoomError> {
        let payload = serde_json::json!({
            "pageNum": page_num.max(1),
            "pageSize": page_size.clamp(1, 100),
            "year": year.trim(),
            "range": {
                "startTime": start_date.trim(),
                "endTime": end_date.trim(),
            }
        });
        let json = self
            .post_json("/api/reserve/historyRecord", &payload)
            .await?;
        Ok(parse_reservations_json(&json, false))
    }

    /// Submits a teaching building study room reservation (`POST /site/api/reserve/addReserve`).
    pub async fn add_reserve(
        &self,
        req: &TeachingStudyRoomAddReserveRequest,
    ) -> Result<TeachingStudyRoomWriteReceipt, TeachingStudyRoomError> {
        if req.scene_uuid.trim().is_empty()
            || req.site_uuid.trim().is_empty()
            || req.reserve_date.trim().is_empty()
            || req.start_time.trim().is_empty()
            || req.end_time.trim().is_empty()
        {
            return Err(TeachingStudyRoomError::InvalidInput(
                "scene_uuid, site_uuid, reserve_date, start_time, end_time are required",
            ));
        }
        let payload = serde_json::json!({
            "sceneUuid": req.scene_uuid.trim(),
            "siteUuid": req.site_uuid.trim(),
            "reserveDate": req.reserve_date.trim(),
            "startDate": req.reserve_date.trim(),
            "endDate": req.reserve_date.trim(),
            "startTime": req.start_time.trim(),
            "endTime": req.end_time.trim(),
            "title": req.title.trim(),
            "memberIds": req.member_ids,
            "remark": req.remark.as_deref().unwrap_or_default(),
        });
        let json = self.post_json("/api/reserve/addReserve", &payload).await?;
        Ok(parse_write_receipt(&json))
    }

    /// Cancels a teaching building study room reservation (`POST /site/api/reserve/cancelReserve`).
    pub async fn cancel_reserve(
        &self,
        reserve_uuid: &str,
        reason: Option<&str>,
    ) -> Result<TeachingStudyRoomWriteReceipt, TeachingStudyRoomError> {
        let reserve_uuid = reserve_uuid.trim();
        if reserve_uuid.is_empty() {
            return Err(TeachingStudyRoomError::InvalidInput(
                "reserve_uuid must not be empty",
            ));
        }
        let payload = serde_json::json!({
            "uuid": reserve_uuid,
            "reserveUuid": reserve_uuid,
            "reason": reason.unwrap_or_default().trim(),
        });
        let json = self
            .post_json("/api/reserve/cancelReserve", &payload)
            .await?;
        Ok(parse_write_receipt(&json))
    }
}

fn check_api_envelope(json: &serde_json::Value) -> Result<(), TeachingStudyRoomError> {
    let code = json
        .get("code")
        .and_then(|v| v.as_i64().or_else(|| v.as_str().and_then(|s| s.parse().ok())));
    let msg = json
        .get("msg")
        .or_else(|| json.get("message"))
        .and_then(|v| v.as_str())
        .unwrap_or_default();

    if matches!(code, Some(401) | Some(403) | Some(10001) | Some(10002))
        || crate::sports_read::venue_json_is_auth_expired(json)
        || msg.contains("未登录")
        || msg.contains("登录失效")
        || msg.contains("登录过期")
        || msg.contains("token")
            && (msg.contains("失效") || msg.contains("过期") || msg.contains("无效"))
    {
        return Err(TeachingStudyRoomError::SessionExpired);
    }

    if let Some(c) = code {
        if c != 0 && c != 200 && c != 1 {
            let reason = if msg.is_empty() {
                format!("code={c}")
            } else {
                msg.to_owned()
            };
            return Err(TeachingStudyRoomError::UpstreamRefused(reason));
        }
    }
    if json.get("success").and_then(|v| v.as_bool()) == Some(false) {
        let reason = if msg.is_empty() {
            "request failed".to_owned()
        } else {
            msg.to_owned()
        };
        return Err(TeachingStudyRoomError::UpstreamRefused(reason));
    }
    Ok(())
}

fn extract_cas_login_url(json: &serde_json::Value) -> Option<String> {
    if let Some(data) = json.get("data") {
        if let Some(s) = data.as_str().filter(|s| s.starts_with("http")) {
            return Some(s.to_owned());
        }
        if let Some(arr) = data.as_array() {
            for item in arr {
                if let Some(u) = item.as_str().filter(|s| s.starts_with("http")) {
                    return Some(u.to_owned());
                }
                for key in ["loginUrl", "casUrl", "url", "href"] {
                    if let Some(u) = item
                        .get(key)
                        .and_then(|v| v.as_str())
                        .filter(|s| s.starts_with("http"))
                    {
                        return Some(u.to_owned());
                    }
                }
            }
        }
        for key in ["loginUrl", "casUrl", "url", "href"] {
            if let Some(u) = data
                .get(key)
                .and_then(|v| v.as_str())
                .filter(|s| s.starts_with("http"))
            {
                return Some(u.to_owned());
            }
        }
    }
    None
}

fn extract_token_from_json(json: &serde_json::Value) -> Option<String> {
    let candidates = [json.get("data"), Some(json)];
    for container in candidates.into_iter().flatten() {
        if let Some(s) = container.as_str().map(str::trim).filter(|s| !s.is_empty()) {
            return Some(s.to_owned());
        }
        for key in ["token", "accessToken", "access_token", "jwt"] {
            if let Some(s) = container
                .get(key)
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                return Some(s.to_owned());
            }
        }
    }
    None
}

fn extract_data_array(json: &serde_json::Value) -> Vec<&serde_json::Value> {
    if let Some(arr) = json.as_array() {
        return arr.iter().collect();
    }
    if let Some(data) = json.get("data") {
        if let Some(arr) = data.as_array() {
            return arr.iter().collect();
        }
        for key in ["records", "list", "rows", "items", "content"] {
            if let Some(arr) = data.get(key).and_then(|v| v.as_array()) {
                return arr.iter().collect();
            }
        }
    }
    for key in ["records", "list", "rows", "items"] {
        if let Some(arr) = json.get(key).and_then(|v| v.as_array()) {
            return arr.iter().collect();
        }
    }
    Vec::new()
}

fn opt_str(v: &serde_json::Value, keys: &[&str]) -> Option<String> {
    for key in keys {
        if let Some(val) = v.get(*key) {
            if let Some(s) = val.as_str().map(str::trim).filter(|s| !s.is_empty()) {
                return Some(s.to_owned());
            }
            if let Some(n) = val.as_i64() {
                return Some(n.to_string());
            }
        }
    }
    None
}

/// Parses `/site/api/site/scene/list` response JSON.
pub fn parse_scenes_json(json: &serde_json::Value) -> Vec<TeachingStudyRoomScene> {
    extract_data_array(json)
        .into_iter()
        .filter_map(|item| {
            let uuid = opt_str(item, &["uuid", "sceneUuid", "id"])?;
            let name = opt_str(item, &["sceneName", "name", "title"])
                .unwrap_or_else(|| "教学楼研讨间".to_owned());
            Some(TeachingStudyRoomScene {
                uuid,
                name,
                campus: opt_str(item, &["campusName", "campus"]),
                building: opt_str(item, &["buildingName", "building", "address"]),
                site_type: opt_str(item, &["siteType", "type"]),
                open_time: opt_str(item, &["openTime", "timeRange"]),
                description: opt_str(item, &["remark", "description", "intro"]),
            })
        })
        .collect()
}

/// Returns today's date in Beijing time (`UTC+8`, `YYYY-MM-DD`).
fn campus_today_iso() -> String {
    let beijing = chrono::FixedOffset::east_opt(8 * 3600).expect("valid UTC+8");
    chrono::Utc::now()
        .with_timezone(&beijing)
        .format("%Y-%m-%d")
        .to_string()
}

/// Returns `true` when `date` (`YYYY-MM-DD`) is strictly after `today` (`YYYY-MM-DD`).
pub fn is_future_date_relative_to(date: &str, today: &str) -> bool {
    let Ok(target) = chrono::NaiveDate::parse_from_str(date.trim(), "%Y-%m-%d") else {
        return false;
    };
    let Ok(base) = chrono::NaiveDate::parse_from_str(today.trim(), "%Y-%m-%d") else {
        return false;
    };
    target > base
}

/// Builds the JSON payload for `POST /site/api/reserve/current/page`.
///
/// Uses `"CURRENT_RESERVE"` for today and `"PERIOD_RESERVE"` with
/// `reserveStartDate`/`reserveEndDate` for future dates.
pub fn build_availability_page_payload(
    scene_uuid: &str,
    date: &str,
    is_future: bool,
    page_num: u32,
    page_size: u32,
) -> serde_json::Value {
    let resv_kind = if is_future {
        "PERIOD_RESERVE"
    } else {
        "CURRENT_RESERVE"
    };
    let mut payload = serde_json::json!({
        "reserveDate": date.trim(),
        "pageNum": page_num.max(1),
        "pageSize": page_size.clamp(1, 100),
        "resvKind": resv_kind,
    });
    if is_future {
        payload["reserveStartDate"] = serde_json::Value::String(date.trim().to_owned());
        payload["reserveEndDate"] = serde_json::Value::String(date.trim().to_owned());
    }
    if !scene_uuid.trim().is_empty() {
        payload["sceneUuid"] = serde_json::Value::String(scene_uuid.trim().to_owned());
    }
    payload
}

/// Builds the JSON payload for `POST /site/api/reserve/current/period`.
pub fn build_period_availability_payload(
    scene_uuid: &str,
    site_uuid: &str,
    site_type: &str,
    start_date: &str,
    end_date: &str,
    start_time: &str,
    end_time: &str,
) -> serde_json::Value {
    serde_json::json!({
        "sceneUuid": scene_uuid.trim(),
        "siteUuid": site_uuid.trim(),
        "siteType": if site_type.trim().is_empty() { "DEV" } else { site_type.trim() },
        "resvKind": "PERIOD_RESERVE",
        "reserveStartDate": start_date.trim(),
        "reserveEndDate": end_date.trim(),
        "startTime": start_time.trim(),
        "endTime": end_time.trim(),
    })
}

/// Parses `POST /site/api/reserve/current/period` JSON (`data.groupReserveVos`)
/// for a specific `target_date` (`YYYY-MM-DD`), returning
/// `(open_status, reserve_status, slots)`.
pub fn parse_period_availability_json(
    json: &serde_json::Value,
    target_date: &str,
) -> Option<(String, String, Vec<TeachingStudyRoomSlot>)> {
    let target_date = target_date.trim();
    let groups = json
        .get("data")
        .and_then(|d| {
            d.get("groupReserveVos")
                .and_then(|v| v.as_array())
                .or_else(|| d.as_array())
        })?;
    let entry = groups.iter().find(|g| {
        opt_str(g, &["currentDate", "reserveDate", "date"])
            .is_some_and(|d| d == target_date)
    })?;
    let open_status = entry
        .get("openRule")
        .and_then(|r| r.get("openStatus"))
        .and_then(|v| v.as_str())
        .or_else(|| entry.get("openStatus").and_then(|v| v.as_str()))
        .unwrap_or("Y")
        .to_owned();
    let reserve_status = entry
        .get("reserveStatus")
        .and_then(|r| r.get("reserveStatus"))
        .and_then(|v| v.as_str())
        .or_else(|| entry.get("reserveStatus").and_then(|v| v.as_str()))
        .unwrap_or("Y")
        .to_owned();
    let base_bookable = open_status == "Y" && reserve_status == "Y";
    let slots = parse_room_slots(entry, base_bookable);
    Some((open_status, reserve_status, slots))
}

/// Parses `/site/api/site/choose` response JSON.
pub fn parse_choose_sites_json(
    json: &serde_json::Value,
    default_scene_uuid: &str,
) -> Vec<TeachingStudyRoomItem> {
    extract_data_array(json)
        .into_iter()
        .filter_map(|item| {
            let uuid = opt_str(item, &["uuid", "siteUuid", "id"])?;
            let name = opt_str(item, &["siteName", "roomName", "name"])
                .unwrap_or_else(|| "研讨间".to_owned());
            let scene_uuid = opt_str(item, &["sceneUuid"])
                .unwrap_or_else(|| default_scene_uuid.to_owned());
            Some(TeachingStudyRoomItem {
                uuid,
                scene_uuid,
                name,
                building: opt_str(item, &["buildingName", "building", "sceneName"]),
                floor: opt_str(item, &["floorName", "floor"]),
                capacity: item
                    .get("capacity")
                    .or_else(|| item.get("seatNum"))
                    .or_else(|| item.get("maxPeople"))
                    .and_then(|v| v.as_u64())
                    .map(|n| n as u32),
                equipment: opt_str(item, &["equipment", "facilities", "deviceInfo"]),
                open_status: opt_str(item, &["openStatus"]).unwrap_or_else(|| "Y".to_owned()),
                reserve_status: opt_str(item, &["reserveStatus"]).unwrap_or_else(|| "Y".to_owned()),
                open_time: opt_str(item, &["openTime", "timeRange"]),
                slots: Vec::new(),
            })
        })
        .collect()
}

/// Parses `/site/api/reserve/current/page` response JSON with time slicing,
/// `reserveInfo` occupancy, and `reserveRule.laterLineTime` capping.
pub fn parse_availability_page_json(
    json: &serde_json::Value,
    default_scene_uuid: &str,
) -> Vec<TeachingStudyRoomItem> {
    extract_data_array(json)
        .into_iter()
        .filter_map(|item| {
            let uuid = opt_str(item, &["uuid", "siteUuid", "id"])?;
            let name = opt_str(item, &["siteName", "roomName", "name"])
                .unwrap_or_else(|| "研讨间".to_owned());
            let scene_uuid = opt_str(item, &["sceneUuid"])
                .unwrap_or_else(|| default_scene_uuid.to_owned());
            let open_status = item
                .get("openRule")
                .and_then(|r| r.get("openStatus"))
                .and_then(|v| v.as_str())
                .or_else(|| item.get("openStatus").and_then(|v| v.as_str()))
                .unwrap_or("Y")
                .to_owned();
            let reserve_status = item
                .get("reserveStatus")
                .and_then(|r| r.get("reserveStatus"))
                .and_then(|v| v.as_str())
                .or_else(|| item.get("reserveStatus").and_then(|v| v.as_str()))
                .unwrap_or("Y")
                .to_owned();
            let base_bookable = open_status == "Y" && reserve_status == "Y";
            let slots = parse_room_slots(item, base_bookable);

            Some(TeachingStudyRoomItem {
                uuid,
                scene_uuid,
                name,
                building: opt_str(item, &["buildingName", "building", "sceneName"]),
                floor: opt_str(item, &["floorName", "floor"]),
                capacity: item
                    .get("capacity")
                    .or_else(|| item.get("seatNum"))
                    .or_else(|| item.get("maxPeople"))
                    .and_then(|v| v.as_u64())
                    .map(|n| n as u32),
                equipment: opt_str(item, &["equipment", "facilities", "deviceInfo"]),
                open_status,
                reserve_status,
                open_time: opt_str(item, &["openTime", "timeRange"]),
                slots,
            })
        })
        .collect()
}

fn parse_clock_minutes(raw: &str) -> Option<u32> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let clock = trimmed
        .rsplit_once([' ', 'T'])
        .map(|(_, tail)| tail)
        .unwrap_or(trimmed);
    let mut parts = clock.split(':');
    let hour: u32 = parts.next()?.parse().ok()?;
    let minute: u32 = parts.next()?.parse().ok()?;
    if hour == 24 && minute == 0 {
        return Some(1440);
    }
    if hour >= 24 || minute >= 60 {
        return None;
    }
    Some(hour * 60 + minute)
}

fn format_clock(minutes: u32) -> String {
    let clamped = minutes.min(1440);
    format!("{:02}:{:02}", clamped / 60, clamped % 60)
}

fn extract_ranges(val: Option<&serde_json::Value>) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let Some(val) = val else {
        return out;
    };
    if let Some(arr) = val.as_array() {
        for r in arr {
            if let (Some(s), Some(e)) = (
                r.get("startTime")
                    .or_else(|| r.get("beginTime"))
                    .and_then(|v| v.as_str()),
                r.get("endTime").and_then(|v| v.as_str()),
            ) {
                out.push((s.trim().to_owned(), e.trim().to_owned()));
            }
        }
    } else if let Some(obj) = val.as_object() {
        if let (Some(s), Some(e)) = (
            obj.get("startTime")
                .or_else(|| obj.get("beginTime"))
                .and_then(|v| v.as_str()),
            obj.get("endTime").and_then(|v| v.as_str()),
        ) {
            out.push((s.trim().to_owned(), e.trim().to_owned()));
        }
    }
    out
}

fn parse_room_slots(item: &serde_json::Value, base_bookable: bool) -> Vec<TeachingStudyRoomSlot> {
    let step = [
        item.get("reserveRule"),
        item.get("openRule"),
        Some(item),
    ]
    .into_iter()
    .flatten()
    .find_map(|c| {
        ["timeUnit", "unitTime", "stepMinutes", "minTime", "minResvTime"]
            .into_iter()
            .find_map(|k| {
                let raw = c
                    .get(k)
                    .and_then(|v| v.as_u64().or_else(|| v.as_str().and_then(|s| s.parse().ok())))?;
                if (15..=240).contains(&raw) {
                    Some(raw as u32)
                } else {
                    None
                }
            })
    })
    .unwrap_or(DEFAULT_SLOT_STEP_MINUTES);

    let later_cap = item
        .get("reserveRule")
        .and_then(|r| r.get("laterLineTime"))
        .and_then(|v| v.as_str())
        .and_then(parse_clock_minutes);

    let mut occupied: Vec<(u32, u32)> = Vec::new();
    for container in [item.get("reserveStatus"), Some(item)].into_iter().flatten() {
        for key in ["reserveInfo", "usedRange", "occupiedRange", "unavailableRange", "reserveList"] {
            for (s, e) in extract_ranges(container.get(key)) {
                if let (Some(sm), Some(em)) = (parse_clock_minutes(&s), parse_clock_minutes(&e))
                    && em > sm
                {
                    occupied.push((sm, em));
                }
            }
        }
    }

    let mut ranges = extract_ranges(
        item.get("reserveStatus")
            .and_then(|r| r.get("availableRange")),
    );
    if ranges.is_empty() {
        ranges = extract_ranges(item.get("openRule").and_then(|r| r.get("openTime")));
    }

    let mut slots = Vec::new();
    for (s, e) in ranges {
        let (Some(sm), Some(mut em)) = (parse_clock_minutes(&s), parse_clock_minutes(&e)) else {
            continue;
        };
        if em == 1439 && sm % step == 0 {
            em = 1440;
        }
        if let Some(cap) = later_cap {
            if cap > sm && cap < em {
                em = cap;
            }
        }
        let mut cursor = sm;
        while cursor < em {
            let next = (cursor + step).min(em);
            let is_occ = occupied.iter().any(|&(os, oe)| cursor < oe && os < next);
            let available = base_bookable && !is_occ;
            let start_time = format_clock(cursor);
            let end_time = format_clock(next);
            slots.push(TeachingStudyRoomSlot {
                time_session: format!("{start_time}-{end_time}"),
                start_time,
                end_time,
                available,
                status: if available {
                    "available".to_owned()
                } else if is_occ {
                    "occupied".to_owned()
                } else {
                    "closed".to_owned()
                },
            });
            cursor = next;
        }
    }
    slots
}

/// Parses `/site/api/reserve/reserveRecord` or `/site/api/reserve/historyRecord`.
pub fn parse_reservations_json(
    json: &serde_json::Value,
    default_cancellable: bool,
) -> Vec<TeachingStudyRoomReservation> {
    extract_data_array(json)
        .into_iter()
        .filter_map(|item| {
            let uuid = opt_str(item, &["uuid", "reserveUuid", "id"])?;
            let status_name = opt_str(item, &["statusName", "reserveStatusName", "stateName"])
                .unwrap_or_default();
            let status = opt_str(item, &["status", "reserveStatus", "state"])
                .unwrap_or_else(|| status_name.clone());
            let terminal = status_name.contains("取消")
                || status_name.contains("结束")
                || status_name.contains("完成")
                || status_name.contains("违约")
                || status_name.contains("作废");
            let can_cancel = item
                .get("canCancel")
                .and_then(|v| v.as_bool())
                .unwrap_or(default_cancellable && !terminal);
            Some(TeachingStudyRoomReservation {
                uuid,
                order_no: opt_str(item, &["orderNo", "reserveNo", "code"]),
                scene_name: opt_str(item, &["sceneName", "buildingName"])
                    .unwrap_or_else(|| "教学楼".to_owned()),
                site_name: opt_str(item, &["siteName", "roomName", "name"])
                    .unwrap_or_else(|| "研讨间".to_owned()),
                reserve_date: opt_str(item, &["reserveDate", "startDate", "date"])
                    .unwrap_or_default(),
                start_time: opt_str(item, &["startTime", "beginTime"]).unwrap_or_default(),
                end_time: opt_str(item, &["endTime"]).unwrap_or_default(),
                status,
                status_name,
                can_cancel,
                remark: opt_str(item, &["remark", "title", "memo"]),
            })
        })
        .collect()
}

fn parse_write_receipt(json: &serde_json::Value) -> TeachingStudyRoomWriteReceipt {
    let msg = opt_str(json, &["msg", "message"]).unwrap_or_else(|| "ok".to_owned());
    let order_uuid = json
        .get("data")
        .and_then(|d| {
            d.as_str()
                .map(str::to_owned)
                .or_else(|| opt_str(d, &["uuid", "reserveUuid", "orderUuid", "id"]))
        });
    TeachingStudyRoomWriteReceipt {
        accepted: true,
        order_uuid,
        message: msg,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_scenes_and_availability_with_reserve_info_and_later_line_cap() {
        let scenes_json = serde_json::json!({
            "code": 200,
            "data": [
                {"uuid": "sc-1", "sceneName": "第六教学楼", "campusName": "主校区"}
            ]
        });
        let scenes = parse_scenes_json(&scenes_json);
        assert_eq!(scenes.len(), 1);
        assert_eq!(scenes[0].uuid, "sc-1");
        assert_eq!(scenes[0].name, "第六教学楼");

        let page_json = serde_json::json!({
            "code": 200,
            "data": {
                "records": [{
                    "uuid": "rm-6a101",
                    "sceneUuid": "sc-1",
                    "siteName": "六教6A101研讨间",
                    "capacity": 8,
                    "openRule": {
                        "openStatus": "Y",
                        "openTime": [{"startTime": "08:00:00", "endTime": "23:59:59"}]
                    },
                    "reserveRule": {
                        "timeUnit": 60,
                        "laterLineTime": "12:00:00"
                    },
                    "reserveStatus": {
                        "reserveStatus": "Y"
                    },
                    "reserveInfo": [
                        {"startTime": "2026-12-16 09:00:00", "endTime": "2026-12-16 11:00:00"}
                    ]
                }]
            }
        });
        let items = parse_availability_page_json(&page_json, "sc-1");
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].slots.len(), 4); // 08-09, 09-10, 10-11, 11-12
        assert!(items[0].slots[0].available);
        assert!(!items[0].slots[1].available);
        assert_eq!(items[0].slots[1].status, "occupied");
        assert!(!items[0].slots[2].available);
        assert!(items[0].slots[3].available);
    }

    #[test]
    fn parses_reservations_and_terminal_cancel_flags() {
        let json = serde_json::json!({
            "code": 200,
            "data": {
                "records": [
                    {
                        "uuid": "r-1",
                        "sceneName": "六教",
                        "siteName": "6A101",
                        "reserveDate": "2026-12-16",
                        "startTime": "14:00",
                        "endTime": "16:00",
                        "status": "1",
                        "statusName": "已预约"
                    },
                    {
                        "uuid": "r-2",
                        "sceneName": "六教",
                        "siteName": "6A102",
                        "reserveDate": "2026-12-15",
                        "startTime": "10:00",
                        "endTime": "12:00",
                        "status": "3",
                        "statusName": "已取消"
                    }
                ]
            }
        });
        let list = parse_reservations_json(&json, true);
        assert_eq!(list.len(), 2);
        assert!(list[0].can_cancel);
        assert!(!list[1].can_cancel);
    }

    #[test]
    fn adapter_tracks_token_and_cookie_session_readiness() {
        let transport = CampusHttpTransport::new("thukit-test/1.0").expect("transport");
        let mut adapter = TeachingStudyRoomAdapter::default_with_transport(transport)
            .expect("adapter");
        assert!(!adapter.has_token());
        assert!(!adapter.is_session_ready());

        adapter.mark_cookie_session_ready();
        assert!(!adapter.has_token());
        assert!(adapter.is_session_ready());

        adapter.clear_token();
        assert!(!adapter.is_session_ready());

        adapter.set_token("sample-session-value".to_owned());
        assert!(adapter.has_token());
        assert!(adapter.is_session_ready());

        adapter.clear_token();
        assert!(!adapter.has_token());
        assert!(!adapter.is_session_ready());
    }

    #[test]
    fn extracts_cas_login_url_from_string_array() {
        let json = serde_json::json!({
            "code": 0,
            "data": [
                "https://id.tsinghua.edu.cn/do/off/ui/auth/login/form/bb12822e26db8e02277789b4df8fb30f/0"
            ]
        });
        assert_eq!(
            extract_cas_login_url(&json).as_deref(),
            Some("https://id.tsinghua.edu.cn/do/off/ui/auth/login/form/bb12822e26db8e02277789b4df8fb30f/0")
        );
    }

    #[test]
    fn future_date_detection_and_period_payloads_distinguish_today_from_tomorrow() {
        assert!(!is_future_date_relative_to("2026-12-16", "2026-12-16"));
        assert!(!is_future_date_relative_to("2026-12-15", "2026-12-16"));
        assert!(is_future_date_relative_to("2026-12-17", "2026-12-16"));

        let today_payload = build_availability_page_payload("sc-1", "2026-12-16", false, 1, 20);
        assert_eq!(today_payload["resvKind"], "CURRENT_RESERVE");
        assert!(today_payload.get("reserveStartDate").is_none());

        let tomorrow_payload = build_availability_page_payload("sc-1", "2026-12-17", true, 1, 20);
        assert_eq!(tomorrow_payload["resvKind"], "PERIOD_RESERVE");
        assert_eq!(tomorrow_payload["reserveDate"], "2026-12-17");
        assert_eq!(tomorrow_payload["reserveStartDate"], "2026-12-17");
        assert_eq!(tomorrow_payload["reserveEndDate"], "2026-12-17");

        let period_payload = build_period_availability_payload(
            "sc-1",
            "room-1",
            "DEV",
            "2026-12-17",
            "2026-12-17",
            "07:00",
            "23:00",
        );
        assert_eq!(period_payload["resvKind"], "PERIOD_RESERVE");
        assert_eq!(period_payload["siteUuid"], "room-1");
        assert_eq!(period_payload["reserveStartDate"], "2026-12-17");
        assert_eq!(period_payload["reserveEndDate"], "2026-12-17");
    }

    #[test]
    fn parses_period_availability_group_reserve_vos_for_target_future_date() {
        let json = serde_json::json!({
            "code": 200,
            "data": {
                "groupReserveVos": [
                    {
                        "currentDate": "2026-12-16",
                        "openRule": {
                            "openStatus": "Y",
                            "openTime": [{"startTime": "08:00", "endTime": "11:00"}]
                        },
                        "reserveStatus": {
                            "reserveStatus": "Y",
                            "reserveInfo": [
                                {"startTime": "08:00", "endTime": "11:00"}
                            ]
                        }
                    },
                    {
                        "currentDate": "2026-12-17",
                        "openRule": {
                            "openStatus": "Y",
                            "openTime": [{"startTime": "08:00", "endTime": "11:00"}]
                        },
                        "reserveStatus": {
                            "reserveStatus": "Y",
                            "reserveInfo": [
                                {"startTime": "09:00", "endTime": "10:00"}
                            ]
                        }
                    }
                ]
            }
        });
        let (today_open, today_resv, today_slots) =
            parse_period_availability_json(&json, "2026-12-16").expect("today entry");
        assert_eq!(today_open, "Y");
        assert_eq!(today_resv, "Y");
        assert!(today_slots.iter().all(|s| !s.available));

        let (tmrw_open, tmrw_resv, tmrw_slots) =
            parse_period_availability_json(&json, "2026-12-17").expect("tomorrow entry");
        assert_eq!(tmrw_open, "Y");
        assert_eq!(tmrw_resv, "Y");
        assert_eq!(tmrw_slots.len(), 3);
        assert!(tmrw_slots[0].available);
        assert!(!tmrw_slots[1].available);
        assert!(tmrw_slots[2].available);
    }
}
