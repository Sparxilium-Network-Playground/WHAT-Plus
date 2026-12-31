//! 端到端：真的啟動 SSH 服務，用 whatplus-ssh 用戶端連線。

use std::sync::Arc;

use what_core::{Source, TokenCounts, UsageRecord};
use whatplus_proto::{AgentKeyInput, Request, Response, Role};
use whatplus_ssh::client::{ConnectError, ConnectOptions, Connection};
use whatplus_ssh::keys;

use super::serve_on;
use crate::app::App;
use crate::auth::{AuthHolder, AuthSnapshot};
use crate::config::Settings;
use crate::db::{NewKey, Store};
use crate::discord::Discord;

struct Fixture {
    port: u16,
    ws_port: u16,
    host_fp: String,
    store: Arc<Store>,
}

fn new_key(name: &str) -> (Arc<whatplus_ssh::PrivateKey>, String) {
    let (private, public) = keys::generate_ed25519(name).unwrap();
    let key = whatplus_ssh::PrivateKey::from_openssh(private.as_bytes()).unwrap();
    (Arc::new(key), public)
}

fn register(store: &Store, name: &str, role: Role, public: &str) -> i64 {
    let key = keys::parse_ed25519_public_key(public).unwrap();
    store
        .add_key(NewKey {
            name,
            role,
            public_key: public,
            fingerprint: &keys::fingerprint(&key),
            allowed_cidrs: &[],
        })
        .unwrap()
}

async fn start(store: Arc<Store>) -> Fixture {
    let (private, _) = keys::generate_ed25519("host").unwrap();
    let host_key = whatplus_ssh::PrivateKey::from_openssh(private.as_bytes()).unwrap();
    let host_fp = keys::fingerprint(host_key.public_key());
    let settings = Settings::parse("timezone=Asia/Taipei").unwrap();
    let app = Arc::new(App {
        store: store.clone(),
        auth: Arc::new(AuthHolder::new(AuthSnapshot::load(&store).unwrap())),
        discord: Discord::new(Err(anyhow::anyhow!("no token in tests")), store.clone()),
        pricing: Arc::new(crate::pricing::Pricing::load(std::path::Path::new(
            "/nonexistent-whatplus-pricing",
        ))),
        settings,
        host_fingerprint: host_fp.clone(),
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let ws_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let ws_port = ws_listener.local_addr().unwrap().port();
    tokio::spawn(serve_on(listener, app.clone(), host_key.clone()));
    tokio::spawn(super::ws::serve_on(ws_listener, app, host_key));
    Fixture {
        port,
        ws_port,
        host_fp,
        store,
    }
}

fn opts(f: &Fixture, key: &Arc<whatplus_ssh::PrivateKey>, known: Option<&str>) -> ConnectOptions {
    ConnectOptions {
        host: "127.0.0.1".into(),
        port: f.port,
        tunnel: None,
        key: key.clone(),
        known_fingerprint: known.map(str::to_string),
        client_name: "test".into(),
    }
}

/// 經由 WebSocket 入口連線（帶 Access token 標頭；伺服器本身不檢查它）。
fn ws_opts(
    f: &Fixture,
    key: &Arc<whatplus_ssh::PrivateKey>,
    known: Option<&str>,
) -> ConnectOptions {
    ConnectOptions {
        tunnel: Some(whatplus_ssh::ws::Tunnel {
            url: format!("ws://127.0.0.1:{}/", f.ws_port),
            access: Some(whatplus_ssh::ws::AccessToken {
                client_id: "id.access".into(),
                client_secret: "secret".into(),
            }),
        }),
        ..opts(f, key, known)
    }
}

fn record() -> UsageRecord {
    UsageRecord {
        source: Source::ClaudeCode,
        timestamp: jiff::Timestamp::now(),
        model: "claude-test".into(),
        project: "proj".into(),
        session_id: "s".into(),
        tokens: TokenCounts {
            input: 100,
            output: 50,
            ..Default::default()
        },
        cost_usd: 0.25,
        pricing_missing: false,
        pricing: None,
    }
}

fn priced_record() -> UsageRecord {
    UsageRecord {
        model: "claude-sonnet-4-5".into(),
        session_id: "s2".into(),
        // 來源端宣稱的費用會被伺服器重新計算取代。
        cost_usd: 999.0,
        pricing: Some(what_core::PricingInput::Claude(
            what_core::ClaudePricingInput {
                model: Some("claude-sonnet-4-5".into()),
                input_tokens: 1000,
                output_tokens: 500,
                cache_creation_input_tokens: 0,
                cache_read_input_tokens: 0,
                cache_creation_split: None,
                speed: None,
                log_cost_usd: None,
            },
        )),
        ..record()
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn tofu_roles_and_upload() {
    let store = Arc::new(Store::open_in_memory().unwrap());
    store.add_allowed_network("127.0.0.0/8").unwrap();
    let (admin_key, admin_pub) = new_key("admin");
    let (agent_key, agent_pub) = new_key("agent");
    let (stranger_key, _) = new_key("stranger");
    register(&store, "me", Role::Admin, &admin_pub);
    let f = start(store).await;

    // 第一次連線：回報伺服器指紋，不登入。
    match Connection::connect(opts(&f, &admin_key, None)).await {
        Err(ConnectError::UnknownHost { fingerprint }) => assert_eq!(fingerprint, f.host_fp),
        other => panic!("expected UnknownHost, got {:?}", other.err()),
    }
    // 指紋不符。
    let wrong = "SHA256:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
    assert!(matches!(
        Connection::connect(opts(&f, &admin_key, Some(wrong))).await,
        Err(ConnectError::HostKeyChanged { .. })
    ));
    // 未註冊的金鑰。
    assert!(matches!(
        Connection::connect(opts(&f, &stranger_key, Some(&f.host_fp))).await,
        Err(ConnectError::AuthRejected)
    ));

    // admin 新增 agent。
    let mut admin = Connection::connect(opts(&f, &admin_key, Some(&f.host_fp)))
        .await
        .unwrap();
    assert_eq!(admin.role, Role::Admin);
    let added = admin
        .request(Request::AddAgentKey {
            key: AgentKeyInput {
                name: "desktop".into(),
                public_key: agent_pub,
                allowed_cidrs: vec![],
            },
        })
        .await
        .unwrap();
    assert!(matches!(added, Response::Saved { .. }));
    // admin 不能上傳。
    assert!(
        admin
            .request(Request::Upload { records: vec![] })
            .await
            .is_err()
    );

    // agent 上傳，重送不重複計算；不能讀設定。
    let mut agent = Connection::connect(opts(&f, &agent_key, Some(&f.host_fp)))
        .await
        .unwrap();
    assert_eq!(agent.role, Role::Agent);
    let r = record();
    agent
        .request(Request::Upload {
            records: vec![r.clone()],
        })
        .await
        .unwrap();
    agent
        .request(Request::Upload { records: vec![r] })
        .await
        .unwrap();
    match agent.request(Request::UploadState).await.unwrap() {
        Response::UploadState {
            records,
            latest,
            latest_priced,
        } => {
            assert_eq!(records, 1);
            assert!(latest.is_some());
            assert!(latest_priced.is_none());
        }
        other => panic!("{other:?}"),
    }

    // 附有計價資料的紀錄：伺服器自己計價，不採用來源端送來的費用。
    agent
        .request(Request::Upload {
            records: vec![priced_record()],
        })
        .await
        .unwrap();
    match agent.request(Request::UploadState).await.unwrap() {
        Response::UploadState { latest_priced, .. } => assert!(latest_priced.is_some()),
        other => panic!("{other:?}"),
    }
    let stored = f
        .store
        .records_between(
            jiff::Timestamp::UNIX_EPOCH,
            "2100-01-01T00:00:00Z".parse().unwrap(),
        )
        .unwrap();
    let server_priced = stored
        .iter()
        .find(|r| r.record.model == "claude-sonnet-4-5")
        .unwrap();
    assert!(server_priced.record.cost_usd > 0.0);
    assert_ne!(server_priced.record.cost_usd, 999.0);
    assert!(!server_priced.record.pricing_missing);
    assert!(agent.request(Request::ListKeys).await.is_err());
    let export = Request::ExportDetail {
        range: what_query::RangePreset::All,
        filter: Default::default(),
        offset: 0,
    };
    assert!(agent.request(export).await.is_err());
    let choices = Request::ExportChoices {
        range: what_query::RangePreset::All,
    };
    assert!(agent.request(choices).await.is_err());
    agent.close().await;

    // admin 看得到 agent，不能停用自己（admin 公鑰）。
    let Response::Keys { keys } = admin.request(Request::ListKeys).await.unwrap() else {
        panic!()
    };
    let me = keys.iter().find(|k| k.role == Role::Admin).unwrap();
    assert!(
        admin
            .request(Request::SetAgentKeyEnabled {
                id: me.id,
                enabled: false
            })
            .await
            .is_err()
    );
    let desktop = keys.iter().find(|k| k.name == "desktop").unwrap();
    assert_eq!(desktop.record_count, 2);

    // 預覽報告包含機器名稱。
    let Response::Preview {
        text,
        embed,
        embeds,
    } = admin
        .request(Request::PreviewReport {
            range: whatplus_proto::ManualRange::Today,
            content: Default::default(),
            language: whatplus_proto::Language::En,
        })
        .await
        .unwrap()
    else {
        panic!()
    };
    assert!(text.contains("desktop"), "{text}");
    // 結構化的 embed 與純文字預覽內容一致。
    let embed = embed.expect("embed");
    assert_eq!(embeds, std::slice::from_ref(&embed));
    assert!(text.starts_with(&format!("**{}**", embed.title)), "{text}");
    assert_eq!(embed.footer, "WHAT Plus");
    assert!(!embed.fields.is_empty());

    // 篩選不存在的機器：報告沒有用量，並註明篩選。
    let mut content = whatplus_proto::ReportContent::default();
    content.filter.machines = vec!["nobody".into()];
    let Response::Preview { text, .. } = admin
        .request(Request::PreviewReport {
            range: whatplus_proto::ManualRange::Today,
            content,
            language: whatplus_proto::Language::En,
        })
        .await
        .unwrap()
    else {
        panic!()
    };
    assert!(
        text.contains("No usage") && text.contains("Only: nobody"),
        "{text}"
    );

    // 排程預覽不需要頻道（期間是最近一期：每天 9:00 的排程報告前一天或前兩天）；立即發送需要。
    let schedule = whatplus_proto::Schedule {
        id: 0,
        name: "t".into(),
        kind: whatplus_proto::ScheduleKind::Daily { hour: 9, minute: 0 },
        destination_ids: vec![],
        content: Default::default(),
        enabled: true,
        last_run_at: None,
        last_result: None,
    };
    let Response::Preview { text, .. } = admin
        .request(Request::PreviewSchedule {
            schedule: schedule.clone(),
            language: whatplus_proto::Language::En,
        })
        .await
        .unwrap()
    else {
        panic!()
    };
    assert!(text.contains("Daily usage report"), "{text}");
    assert!(
        admin
            .request(Request::RunSchedule { schedule })
            .await
            .is_err()
    );

    // 除錯資料包含各機器的紀錄統計，不含公鑰內容。
    let Response::Diagnostics { text } = admin.request(Request::GetDiagnostics).await.unwrap()
    else {
        panic!()
    };
    assert!(text.contains("## Records by machine"), "{text}");
    assert!(text.contains("desktop | claude-code |"), "{text}");
    assert!(!text.contains("ssh-ed25519 AAAA"), "{text}");

    // 用量分析：全部機器有今天的費用，篩選不存在的機器則為 0；範圍 0 天被拒絕。
    let analyze = |machines: Vec<String>, range_days: u32| Request::Analyze {
        query: what_query::AnalysisQuery::Overview {
            range_days,
            range: None,
        },
        filter: what_query::AnalysisFilter {
            machines,
            ..Default::default()
        },
    };
    let today_cost = |resp: Response| match resp {
        Response::Analysis {
            result, machines, ..
        } => {
            assert_eq!(machines, vec!["desktop".to_string()]);
            match *result {
                what_query::AnalysisResult::Overview { overview, .. } => overview.today.cost_usd,
                other => panic!("{other:?}"),
            }
        }
        other => panic!("{other:?}"),
    };
    let all = admin.request(analyze(vec![], 30)).await.unwrap();
    assert!(today_cost(all) > 0.25);
    let none = admin
        .request(analyze(vec!["nobody".into()], 30))
        .await
        .unwrap();
    assert_eq!(today_cost(none), 0.0);
    assert!(admin.request(analyze(vec![], 0)).await.is_err());
    // 指定區間：結束早於開始、總覽超過 366 天都被拒絕。
    let between = |since: &str, until: &str| Request::Analyze {
        query: what_query::AnalysisQuery::Overview {
            range_days: 30,
            range: Some(what_query::RangePreset::Between {
                since: since.parse().unwrap(),
                until: until.parse().unwrap(),
            }),
        },
        filter: what_query::AnalysisFilter::default(),
    };
    assert!(
        admin
            .request(between("2026-01-01", "2026-01-31"))
            .await
            .is_ok()
    );
    assert!(
        admin
            .request(between("2026-01-31", "2026-01-01"))
            .await
            .is_err()
    );
    assert!(
        admin
            .request(between("2024-01-01", "2026-01-01"))
            .await
            .is_err()
    );
    // 每小時報表最長 31 天。
    let hours = |range| Request::Analyze {
        query: what_query::AnalysisQuery::Hours { range },
        filter: what_query::AnalysisFilter::default(),
    };
    let Response::Analysis { result, .. } = admin
        .request(hours(what_query::RangePreset::LastDays(3)))
        .await
        .unwrap()
    else {
        panic!()
    };
    match *result {
        what_query::AnalysisResult::Hours { report } => assert_eq!(report.series.len(), 72),
        other => panic!("{other:?}"),
    }
    assert!(
        admin
            .request(hours(what_query::RangePreset::LastDays(32)))
            .await
            .is_err()
    );
    assert!(
        admin
            .request(hours(what_query::RangePreset::All))
            .await
            .is_err()
    );

    // 匯出明細：篩選與 offset 有效，範圍不合理時被拒絕，來源端不能使用。
    let export = |machines: Vec<String>, range, offset| Request::ExportDetail {
        range,
        filter: what_query::AnalysisFilter {
            machines,
            ..Default::default()
        },
        offset,
    };
    let all = what_query::RangePreset::All;
    let count = |resp: Response| match resp {
        Response::ExportDetail { rows, total, .. } => {
            assert!(rows.iter().all(|r| r.machine == "desktop"));
            (rows.len(), total)
        }
        other => panic!("{other:?}"),
    };
    let (rows, total) = count(admin.request(export(vec![], all, 0)).await.unwrap());
    assert!(rows > 0 && rows as u64 == total);
    let past_end = count(admin.request(export(vec![], all, total)).await.unwrap());
    assert_eq!(past_end, (0, total));
    let nobody = export(vec!["nobody".into()], all, 0);
    assert_eq!(count(admin.request(nobody).await.unwrap()), (0, 0));
    // 篩選選項的合計與明細相同；只選一個模型時只回傳那個模型。
    let resp = admin.request(Request::ExportChoices { range: all }).await;
    let Response::ExportChoices { rows, total } = resp.unwrap() else {
        panic!()
    };
    assert!(!rows.is_empty() && rows.len() as u64 == total);
    let model = |name: &str| Request::ExportDetail {
        range: all,
        filter: what_query::AnalysisFilter {
            models: vec![name.into()],
            ..Default::default()
        },
        offset: 0,
    };
    let resp = admin.request(model(&rows[0].model)).await.unwrap();
    let Response::ExportDetail { rows: only, .. } = resp else {
        panic!()
    };
    assert!(!only.is_empty() && only.iter().all(|r| r.model == rows[0].model));
    assert_eq!(count(admin.request(model("none")).await.unwrap()), (0, 0));
    let zero_days = export(vec![], what_query::RangePreset::LastDays(0), 0);
    assert!(admin.request(zero_days).await.is_err());

    // 搜尋價格表；過長的關鍵字被拒絕。
    let Response::PriceList { models, total } = admin
        .request(Request::SearchPrices {
            query: "sonnet 4-5".into(),
        })
        .await
        .unwrap()
    else {
        panic!()
    };
    assert!(total as usize >= models.len() && !models.is_empty());
    assert!(models.iter().any(|m| m.model == "claude-sonnet-4-5"));
    assert!(
        admin
            .request(Request::SearchPrices {
                query: "x".repeat(whatplus_proto::PRICE_QUERY_MAX_CHARS + 1),
            })
            .await
            .is_err()
    );

    // 停用後 agent 無法登入。
    admin
        .request(Request::SetAgentKeyEnabled {
            id: desktop.id,
            enabled: false,
        })
        .await
        .unwrap();
    assert!(matches!(
        Connection::connect(opts(&f, &agent_key, Some(&f.host_fp))).await,
        Err(ConnectError::AuthRejected)
    ));
    admin.close().await;
    drop(f.store);
}

#[tokio::test(flavor = "multi_thread")]
async fn refuses_outside_allowlist_and_without_admin() {
    // 白名單是空的：所有連線在握手前就被關閉。
    let store = Arc::new(Store::open_in_memory().unwrap());
    let (admin_key, admin_pub) = new_key("admin");
    register(&store, "me", Role::Admin, &admin_pub);
    let f = start(store).await;
    assert!(matches!(
        Connection::connect(opts(&f, &admin_key, Some(&f.host_fp))).await,
        Err(ConnectError::Network(_))
    ));

    // 沒有 admin 公鑰：即使 IP 在白名單內也拒絕。
    let store = Arc::new(Store::open_in_memory().unwrap());
    store.add_allowed_network("127.0.0.0/8").unwrap();
    let f = start(store).await;
    assert!(matches!(
        Connection::connect(opts(&f, &admin_key, None)).await,
        Err(ConnectError::Network(_))
    ));
}

#[tokio::test(flavor = "multi_thread")]
async fn websocket_entry_accepts_agent_keys_only() {
    let store = Arc::new(Store::open_in_memory().unwrap());
    store.add_allowed_network("127.0.0.0/8").unwrap();
    let (admin_key, admin_pub) = new_key("admin");
    let (agent_key, agent_pub) = new_key("agent");
    let (stranger_key, _) = new_key("stranger");
    register(&store, "me", Role::Admin, &admin_pub);
    register(&store, "laptop", Role::Agent, &agent_pub);
    let f = start(store).await;

    // 指紋和 SSH port 相同（同一把 host key），TOFU 一樣適用。
    match Connection::connect(ws_opts(&f, &agent_key, None)).await {
        Err(ConnectError::UnknownHost { fingerprint }) => assert_eq!(fingerprint, f.host_fp),
        other => panic!("expected UnknownHost, got {:?}", other.err()),
    }
    let wrong = "SHA256:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
    assert!(matches!(
        Connection::connect(ws_opts(&f, &agent_key, Some(wrong))).await,
        Err(ConnectError::HostKeyChanged { .. })
    ));
    // admin 金鑰不能從 WebSocket 入口登入，未註冊的金鑰也不行。
    assert!(matches!(
        Connection::connect(ws_opts(&f, &admin_key, Some(&f.host_fp))).await,
        Err(ConnectError::AuthRejected)
    ));
    assert!(matches!(
        Connection::connect(ws_opts(&f, &stranger_key, Some(&f.host_fp))).await,
        Err(ConnectError::AuthRejected)
    ));
    // admin 金鑰從 SSH port 仍可登入。
    Connection::connect(opts(&f, &admin_key, Some(&f.host_fp)))
        .await
        .unwrap()
        .close()
        .await;

    let mut agent = Connection::connect(ws_opts(&f, &agent_key, Some(&f.host_fp)))
        .await
        .unwrap();
    assert_eq!(agent.role, Role::Agent);
    agent
        .request(Request::Upload {
            records: vec![record()],
        })
        .await
        .unwrap();
    match agent.request(Request::UploadState).await.unwrap() {
        Response::UploadState { records, .. } => assert_eq!(records, 1),
        other => panic!("{other:?}"),
    }
    assert!(agent.request(Request::ListKeys).await.is_err());
    agent.close().await;

    // 管理客戶端看得到每台機器最近從哪個入口連線，以及用戶端版本。
    let mut admin = Connection::connect(opts(&f, &admin_key, Some(&f.host_fp)))
        .await
        .unwrap();
    let Response::Keys { keys } = admin.request(Request::ListKeys).await.unwrap() else {
        panic!()
    };
    let laptop = keys.iter().find(|k| k.name == "laptop").unwrap();
    assert_eq!(
        laptop.last_seen_entry,
        Some(whatplus_proto::ConnectionEntry::WebSocket)
    );
    assert_eq!(laptop.last_client.as_deref(), Some("test"));
    let me = keys.iter().find(|k| k.name == "me").unwrap();
    assert_eq!(
        me.last_seen_entry,
        Some(whatplus_proto::ConnectionEntry::Direct)
    );
    let Response::Status { status } = admin.request(Request::Status).await.unwrap() else {
        panic!()
    };
    // 測試的設定沒有開啟 websocket.port（入口是測試自己啟動的）。
    assert_eq!(status.websocket.unwrap().port, None);
    admin.close().await;
}
