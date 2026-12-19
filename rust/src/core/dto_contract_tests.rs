//! JSON serialization contract tests for public SDK/engine DTOs and regression
//! tests for real upstream payload parsing fixes.

use serde::Serialize;
use serde_json::Value;

fn assert_json_keys<T: Serialize>(value: &T, expected_keys: &[&str]) {
    let json = serde_json::to_value(value).expect("DTO must serialize to JSON");
    let obj = json.as_object().expect("DTO must serialize to a JSON object");
    let mut actual: Vec<&str> = obj.keys().map(String::as_str).collect();
    actual.sort_unstable();
    let mut expected: Vec<&str> = expected_keys.to_vec();
    expected.sort_unstable();
    assert_eq!(actual, expected, "JSON field contract mismatch");
}

#[test]
fn dto_contract_campus_bus_snapshot() {
    use crate::campus_bus_read::{
        CampusBusNotice, CampusBusSnapshot, ShuttleOperatingHours, ShuttleRoute, ShuttleStop,
        SurroundingTransitGate,
    };
    let snap = CampusBusSnapshot {
        source_url: "https://www.tsinghua.edu.cn/zjqh/syxx/xyjt.htm".into(),
        operating_hours: Some(ShuttleOperatingHours {
            weekday: "07:20-18:00".into(),
            weekend_holiday: "08:30-17:40".into(),
            interval_note: Some("10min".into()),
        }),
        routes: vec![ShuttleRoute {
            id: "inner".into(),
            name: "内环线".into(),
            direction: Some("逆时针".into()),
            departure_hub: Some("世纪林".into()),
            operating_hours: Some("07:20-18:00".into()),
            fare: Some("1元".into()),
            stops: vec![ShuttleStop {
                name: "西门".into(),
                order: 1,
                landmark: None,
                departure_times: vec!["07:20".into()],
            }],
            notes: None,
        }],
        notices: vec![CampusBusNotice {
            title: "乘车须知".into(),
            body: "刷卡乘车".into(),
            hotline: Some("62783237".into()),
            miniprogram_name: Some("清华巴士".into()),
            publisher: None,
            updated_at: None,
        }],
        surrounding_transit: vec![SurroundingTransitGate {
            gate_name: "东南门".into(),
            subway_lines: vec!["15号线".into()],
            bus_lines: vec!["307路".into()],
        }],
        is_fallback: false,
    };
    assert_json_keys(
        &snap,
        &[
            "source_url",
            "operating_hours",
            "routes",
            "notices",
            "surrounding_transit",
            "is_fallback",
        ],
    );
    let roundtrip: CampusBusSnapshot =
        serde_json::from_value(serde_json::to_value(&snap).unwrap()).unwrap();
    assert_eq!(roundtrip, snap);
}

#[test]
fn dto_contract_info_event_week_day_and_media_item() {
    use crate::info_events::{InfoEventMediaItem, InfoEventWeekDay};

    let day = InfoEventWeekDay {
        date: "2026-12-15".into(),
        count: 0,
        weekday: Some("星期二".into()),
        events: Vec::new(),
    };
    assert_json_keys(&day, &["date", "count", "weekday", "events"]);
    let rt_day: InfoEventWeekDay =
        serde_json::from_value(serde_json::to_value(&day).unwrap()).unwrap();
    assert_eq!(rt_day, day);

    let media = InfoEventMediaItem {
        hdrc_id: "ev-001".into(),
        media_type: "image".into(),
        url: "https://info.tsinghua.edu.cn/poster.jpg".into(),
        cover_url: Some("https://info.tsinghua.edu.cn/cover.jpg".into()),
        title: Some("海报".into()),
        file_id: Some("file-1".into()),
        raw_file_type: Some("1".into()),
    };
    assert_json_keys(
        &media,
        &[
            "hdrc_id",
            "media_type",
            "url",
            "cover_url",
            "title",
            "file_id",
            "raw_file_type",
        ],
    );
    let rt_media: InfoEventMediaItem =
        serde_json::from_value(serde_json::to_value(&media).unwrap()).unwrap();
    assert_eq!(rt_media, media);
}

#[test]
fn dto_contract_news_translation_media_and_banner() {
    use crate::info_news::{NewsBannerItem, NewsMediaItem, NewsTranslation};

    let trans = NewsTranslation {
        xxid: "news-001".into(),
        title: "Tsinghua Notice".into(),
        content_html: "<p>Hello</p>".into(),
        content_text: "Hello".into(),
        source_language: Some("zh".into()),
        target_language: Some("en".into()),
    };
    assert_json_keys(
        &trans,
        &[
            "xxid",
            "title",
            "content_html",
            "content_text",
            "source_language",
            "target_language",
        ],
    );
    let rt_trans: NewsTranslation =
        serde_json::from_value(serde_json::to_value(&trans).unwrap()).unwrap();
    assert_eq!(rt_trans, trans);

    let media = NewsMediaItem {
        xxid: "news-001".into(),
        media_type: "video".into(),
        url: "https://info.tsinghua.edu.cn/clip.mp4".into(),
        cover_url: Some("https://info.tsinghua.edu.cn/thumb.jpg".into()),
        title: Some("宣传片".into()),
    };
    assert_json_keys(
        &media,
        &["xxid", "media_type", "url", "cover_url", "title"],
    );
    let rt_media: NewsMediaItem =
        serde_json::from_value(serde_json::to_value(&media).unwrap()).unwrap();
    assert_eq!(rt_media, media);

    let banner = NewsBannerItem {
        id: "banner-1".into(),
        title: "校庆专题".into(),
        image_url: Some("https://info.tsinghua.edu.cn/b1.jpg".into()),
        link_url: Some("https://info.tsinghua.edu.cn/detail/1".into()),
        sort_order: Some(1),
    };
    assert_json_keys(
        &banner,
        &["id", "title", "image_url", "link_url", "sort_order"],
    );
    let rt_banner: NewsBannerItem =
        serde_json::from_value(serde_json::to_value(&banner).unwrap()).unwrap();
    assert_eq!(rt_banner, banner);
}

#[test]
fn dto_contract_career_talk() {
    use crate::career_read::CareerTalk;

    let talk = CareerTalk {
        id: Some("ct-1".into()),
        title: "秋季宣讲会".into(),
        date: "2026-12-15".into(),
        start_time: Some("14:00".into()),
        end_time: Some("16:00".into()),
        time_slot: Some("14:00-16:00".into()),
        venue: Some("职业发展中心东风厅".into()),
        category: Some("专场宣讲".into()),
        is_live: true,
        detail_url: Some("https://career.tsinghua.edu.cn/detail/1".into()),
    };
    assert_json_keys(
        &talk,
        &[
            "id",
            "title",
            "date",
            "start_time",
            "end_time",
            "time_slot",
            "venue",
            "category",
            "is_live",
            "detail_url",
        ],
    );
    let rt: CareerTalk = serde_json::from_value(serde_json::to_value(&talk).unwrap()).unwrap();
    assert_eq!(rt, talk);
}

#[test]
fn dto_contract_hall_event_summary_and_detail() {
    use crate::hall_read::{HallEventDetail, HallEventSummary};

    let summary = HallEventSummary {
        id: 1001,
        title: "新年音乐会".into(),
        category: "演出".into(),
        show_time: "2026-12-31 19:30".into(),
        venue: "新清华学堂".into(),
        ticket_price: Some("80/120".into()),
        sale_time: Some("2026-12-20 10:00".into()),
        status: "售票中".into(),
        poster_url: Some("https://www.hall.tsinghua.edu.cn/p.jpg".into()),
        detail_url: "https://www.hall.tsinghua.edu.cn/detail/1001".into(),
        warm_notice: Some("请提前入场".into()),
    };
    assert_json_keys(
        &summary,
        &[
            "id",
            "title",
            "category",
            "show_time",
            "venue",
            "ticket_price",
            "sale_time",
            "status",
            "poster_url",
            "detail_url",
            "warm_notice",
        ],
    );
    let rt_summary: HallEventSummary =
        serde_json::from_value(serde_json::to_value(&summary).unwrap()).unwrap();
    assert_eq!(rt_summary, summary);

    let detail = HallEventDetail {
        id: 1001,
        title: "新年音乐会".into(),
        show_time: "2026-12-31 19:30".into(),
        venue: "新清华学堂".into(),
        ticket_price: Some("80/120".into()),
        sale_time: Some("2026-12-20 10:00".into()),
        status: "售票中".into(),
        warm_notice: Some("请提前入场".into()),
        poster_url: Some("https://www.hall.tsinghua.edu.cn/p.jpg".into()),
        detail_url: "https://www.hall.tsinghua.edu.cn/detail/1001".into(),
        description: "清华大学新年交响音乐会".into(),
    };
    assert_json_keys(
        &detail,
        &[
            "id",
            "title",
            "show_time",
            "venue",
            "ticket_price",
            "sale_time",
            "status",
            "warm_notice",
            "poster_url",
            "detail_url",
            "description",
        ],
    );
    let rt_detail: HallEventDetail =
        serde_json::from_value(serde_json::to_value(&detail).unwrap()).unwrap();
    assert_eq!(rt_detail, detail);
}

#[test]
fn dto_contract_discover_scope_and_library_building_seats() {
    use crate::discover_lib_read::DiscoverScope;
    use crate::library_traffic_read::LibraryBuildingSeats;

    let scope = DiscoverScope {
        scope_id: "default_scope".into(),
        tab: "everything".into(),
        label: Some("清华馆藏".into()),
        types: "books,articles".into(),
        locations: "main".into(),
    };
    assert_json_keys(&scope, &["scope_id", "tab", "label", "types", "locations"]);
    let rt_scope: DiscoverScope =
        serde_json::from_value(serde_json::to_value(&scope).unwrap()).unwrap();
    assert_eq!(rt_scope, scope);

    let seats = LibraryBuildingSeats {
        area_id: Some(1),
        building_name: "北馆（李文正馆）".into(),
        available_seats: 120,
        total_seats: 500,
        occupied_seats: 380,
        booking_url: Some("https://seat.lib.tsinghua.edu.cn".into()),
    };
    assert_json_keys(
        &seats,
        &[
            "area_id",
            "building_name",
            "available_seats",
            "total_seats",
            "occupied_seats",
            "booking_url",
        ],
    );
    let rt_seats: LibraryBuildingSeats =
        serde_json::from_value(serde_json::to_value(&seats).unwrap()).unwrap();
    assert_eq!(rt_seats, seats);
}

#[test]
fn regression_ecollection_lowercase_databasename_and_detail() {
    let page_json = r#"{"code":200,"msg":"请求成功","data":[{"databasename":"外国教材中心共享版电子教材","newtag":0,"mmsid":"991021498961703966"}]}"#;
    let page = crate::ecollection_read::parse_database_page_json(page_json, 1, 10)
        .expect("must parse lowercase databasename");
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].title, "外国教材中心共享版电子教材");
    assert_eq!(page.items[0].mmsid, "991021498961703966");

    let detail_json = r#"{"code":200,"msg":"请求成功","data":{"databasename":"外国教材中心共享版电子教材","databasealias":"itext爱教材平台","databaseurl":["http://tlink.lib.tsinghua.edu.cn/go?url=http://www.itextbook.cn/f/index"],"introduction":"电子教材教参平台","mmsid":"991021498961703966"}}"#;
    let detail = crate::ecollection_read::parse_database_detail_json(detail_json, "991021498961703966")
        .expect("must parse lowercase detail fields");
    assert_eq!(detail.title, "外国教材中心共享版电子教材");
    assert_eq!(detail.title_en.as_deref(), Some("itext爱教材平台"));
    assert_eq!(detail.description.as_deref(), Some("电子教材教参平台"));
    assert_eq!(
        detail.access_url.as_deref(),
        Some("http://tlink.lib.tsinghua.edu.cn/go?url=http://www.itextbook.cn/f/index")
    );
}

#[test]
fn regression_campus_extras_tlink_sq_json_and_sso_detection() {
    let sq_json = r#"{
        "searchEn": {
            "facetsList": [
                {"id": "tdb_df_text_lang_type", "facetsValueList": [{"label": "中文数据库"}]}
            ],
            "results": [
                {
                    "title": "51CTO学堂",
                    "tableEntityId": 18443,
                    "items": [
                        {"name": "语种", "value": "中文数据库"},
                        {"name": "简介", "value": "IT技能在线学习平台"}
                    ],
                    "tenantServiceList": [
                        {"proxyType": "Direct", "serviceUrl": "https://edu.51cto.com"}
                    ]
                }
            ]
        }
    }"#;
    let overview = crate::campus_extras_read::parse_off_campus_eresources(
        sq_json,
        crate::campus_extras_read::OFF_CAMPUS_ERESOURCES_URL,
    )
    .expect("must parse tlink :sq JSON");
    assert_eq!(overview.items.len(), 1);
    assert_eq!(overview.items[0].name, "51CTO学堂");
    assert_eq!(overview.items[0].id.as_deref(), Some("18443"));
    assert_eq!(overview.items[0].category.as_deref(), Some("中文数据库"));
    assert_eq!(overview.items[0].access_type.as_deref(), Some("Direct"));
    assert_eq!(overview.items[0].url, "https://edu.51cto.com");
    assert_eq!(overview.categories, vec!["中文数据库".to_owned()]);

    let sso_html = r#"<!DOCTYPE html><html><head><title>清华大学用户电子身份服务系统</title></head><body><form action="/do/off/ui/auth/login/form/abc/0"></form></body></html>"#;
    let idx = crate::campus_extras_read::parse_regulations_index(
        sso_html,
        crate::campus_extras_read::REGULATIONS_INDEX_URL,
    )
    .expect("must classify SSO page");
    assert!(idx.requires_sso);
    assert!(idx.categories.is_empty());
}

#[test]
fn regression_finance_comprehensive_has_meaningful_data() {
    let empty_shell = "<html><head><title>财务信息综合查询</title></head><body><div id=\"app\"></div></body></html>";
    let empty_summary = crate::bank_read::parse_finance_comprehensive_summary_body(empty_shell, None)
        .expect("empty shell parses");
    assert!(!empty_summary.has_meaningful_data());

    let valid_json = r#"{"code":0,"data":{"userName":"张三","userNo":"2023000001","deptName":"计算机系"}}"#;
    let valid_summary = crate::bank_read::parse_finance_comprehensive_summary_body(valid_json, None)
        .expect("valid JSON parses");
    assert!(valid_summary.has_meaningful_data());
    assert!(valid_summary.authenticated);
    assert_eq!(valid_summary.user_name.as_deref(), Some("张三"));
    assert_eq!(valid_summary.user_id.as_deref(), Some("2023000001"));
    let _ = Value::Null;
}
