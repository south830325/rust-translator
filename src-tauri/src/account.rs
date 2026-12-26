//! 帳戶：Google / Microsoft 登入，以及把同步資料存到使用者自己的雲端硬碟。
//!
//! - 登入用 OAuth 2.0「桌面 App」流程（PKCE + 本機回呼）：開瀏覽器登入，
//!   登入完成後瀏覽器會轉回 http://127.0.0.1:<隨機埠>，程式在這裡收到授權碼。程式不會碰到密碼。
//! - 長期憑證（refresh token）存在系統的認證管理員（Windows 認證管理員）。
//! - 雲端同步存在使用者自己的空間，不需要我們的伺服器：
//!   Google 雲端硬碟的 appDataFolder、OneDrive 的 App 資料夾（使用者看不到、別的 App 也讀不到）。
//!
//! 每個 App 需要向 Google / Microsoft 申請一組「用戶端 ID」（見 README）：
//! 編譯時用環境變數 MT_GOOGLE_CLIENT_ID / MT_GOOGLE_CLIENT_SECRET / MT_MICROSOFT_CLIENT_ID 帶入，
//! 或在帳戶卡片的「進階：自訂用戶端 ID」填入。

use crate::translator::http;
use rand::{distributions::Alphanumeric, Rng};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{sync::Mutex, time::Duration};
use tauri::State;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    time::{timeout, Instant},
};

const KEYRING_SERVICE: &str = "Mask Translator";
const SYNC_FILE: &str = "mask-translator-sync.json";
const LOGIN_TIMEOUT: Duration = Duration::from_secs(300);

// ---------- 服務設定 ----------

struct Provider {
    id: &'static str,
    name: &'static str,
    auth_url: &'static str,
    token_url: &'static str,
    scopes: &'static str,
    extra: &'static [(&'static str, &'static str)],
    builtin_id: Option<&'static str>,
    builtin_secret: Option<&'static str>,
    /// 回呼網址的主機：Google 用 127.0.0.1；Microsoft 註冊的是 http://localhost（埠號不比對）
    redirect_host: &'static str,
}

const GOOGLE: Provider = Provider {
    id: "google",
    name: "Google",
    auth_url: "https://accounts.google.com/o/oauth2/v2/auth",
    token_url: "https://oauth2.googleapis.com/token",
    scopes: "openid email profile https://www.googleapis.com/auth/drive.appdata",
    // offline + consent：才會拿到 refresh token
    extra: &[("access_type", "offline"), ("prompt", "consent")],
    builtin_id: option_env!("MT_GOOGLE_CLIENT_ID"),
    builtin_secret: option_env!("MT_GOOGLE_CLIENT_SECRET"),
    redirect_host: "127.0.0.1",
};

const MICROSOFT: Provider = Provider {
    id: "microsoft",
    name: "Microsoft",
    auth_url: "https://login.microsoftonline.com/common/oauth2/v2.0/authorize",
    token_url: "https://login.microsoftonline.com/common/oauth2/v2.0/token",
    scopes: "openid profile email offline_access User.Read Files.ReadWrite.AppFolder",
    extra: &[("prompt", "select_account")],
    builtin_id: option_env!("MT_MICROSOFT_CLIENT_ID"),
    builtin_secret: None,
    redirect_host: "localhost",
};

fn find_provider(id: &str) -> Result<&'static Provider, String> {
    match id {
        "google" => Ok(&GOOGLE),
        "microsoft" => Ok(&MICROSOFT),
        _ => Err("不支援的登入方式".into()),
    }
}

/// 前端「進階：自訂用戶端 ID」填的值（沒填就用編譯時帶入的）
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClientOverride {
    client_id: Option<String>,
    client_secret: Option<String>,
}

struct Client {
    id: String,
    secret: Option<String>,
}

fn client(p: &Provider, custom: &Option<ClientOverride>) -> Result<Client, String> {
    let pick = |a: Option<&String>, b: Option<&str>| {
        a.map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .or_else(|| b.map(String::from).filter(|s| !s.is_empty()))
    };
    let c = custom.as_ref();
    let id = pick(c.and_then(|c| c.client_id.as_ref()), p.builtin_id).ok_or_else(|| {
        format!(
            "尚未設定 {} 用戶端 ID：請依 README「帳戶與雲端同步」申請，或在「進階」填入",
            p.name
        )
    })?;
    let secret = pick(c.and_then(|c| c.client_secret.as_ref()), p.builtin_secret);
    Ok(Client { id, secret })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderInfo {
    id: &'static str,
    name: &'static str,
    /// 編譯時有沒有帶入用戶端 ID
    builtin: bool,
}

#[tauri::command]
pub fn account_providers() -> Vec<ProviderInfo> {
    [&GOOGLE, &MICROSOFT]
        .into_iter()
        .map(|p| ProviderInfo {
            id: p.id,
            name: p.name,
            builtin: p.builtin_id.is_some_and(|s| !s.is_empty()),
        })
        .collect()
}

// ---------- PKCE ----------

fn base64url(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity(data.len() * 4 / 3 + 2);
    for chunk in data.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = (b[0] as u32) << 16 | (b[1] as u32) << 8 | b[2] as u32;
        for i in 0..=chunk.len() {
            out.push(T[(n >> (18 - 6 * i) & 63) as usize] as char);
        }
    }
    out
}

fn random_string(n: usize) -> String {
    rand::thread_rng()
        .sample_iter(&Alphanumeric)
        .take(n)
        .map(char::from)
        .collect()
}

fn pkce_challenge(verifier: &str) -> String {
    base64url(&Sha256::digest(verifier.as_bytes()))
}

fn auth_url(p: &Provider, client_id: &str, redirect: &str, state: &str, challenge: &str) -> String {
    let mut params = vec![
        ("client_id", client_id),
        ("redirect_uri", redirect),
        ("response_type", "code"),
        ("scope", p.scopes),
        ("state", state),
        ("code_challenge", challenge),
        ("code_challenge_method", "S256"),
    ];
    params.extend_from_slice(p.extra);
    reqwest::Url::parse_with_params(p.auth_url, &params)
        .expect("固定的網址")
        .to_string()
}

// ---------- 本機回呼 ----------

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'+' => out.push(b' '),
            b'%' => {
                let hex = |k: usize| b.get(k).and_then(|c| (*c as char).to_digit(16));
                match (hex(i + 1), hex(i + 2)) {
                    (Some(h), Some(l)) => {
                        out.push((h * 16 + l) as u8);
                        i += 2;
                    }
                    _ => out.push(b'%'),
                }
            }
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// 從 "GET /?code=..&state=.. HTTP/1.1" 取出查詢參數
fn parse_request_line(line: &str) -> Option<(String, Vec<(String, String)>)> {
    let target = line.split_whitespace().nth(1)?;
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let params = query
        .split('&')
        .filter(|kv| !kv.is_empty())
        .map(|kv| {
            let (k, v) = kv.split_once('=').unwrap_or((kv, ""));
            (percent_decode(k), percent_decode(v))
        })
        .collect();
    Some((path.to_string(), params))
}

const PAGE_OK: &str = "<!doctype html><meta charset=utf-8><title>Mask Translator</title>\
<body style=\"font:16px system-ui;text-align:center;padding-top:15vh\">\
<h2>✅ 登入成功</h2><p>可以關閉這個分頁，回到 Mask Translator。</p></body>";
const PAGE_FAIL: &str = "<!doctype html><meta charset=utf-8><title>Mask Translator</title>\
<body style=\"font:16px system-ui;text-align:center;padding-top:15vh\">\
<h2>登入沒有完成</h2><p>請回到 Mask Translator 再試一次。</p></body>";

/// 同時聽 IPv4 和（如果開得起來）同一個埠的 IPv6：瀏覽器把 localhost 解析成 ::1 時也收得到
async fn accept_any(v4: &TcpListener, v6: Option<&TcpListener>) -> std::io::Result<TcpStream> {
    match v6 {
        Some(v6) => tokio::select! {
            r = v4.accept() => r.map(|(s, _)| s),
            r = v6.accept() => r.map(|(s, _)| s),
        },
        None => v4.accept().await.map(|(s, _)| s),
    }
}

/// 讀一條連線送來的要求；空連線、讀不到東西就回傳 None
async fn read_request(mut sock: TcpStream) -> Option<(TcpStream, String)> {
    let mut buf = Vec::new();
    let mut part = [0u8; 4096];
    let head = async {
        // 要求可能分好幾次送到：讀到標頭結束為止
        while buf.len() < 16 * 1024 && !buf.windows(4).any(|w| w == b"\r\n\r\n") {
            match sock.read(&mut part).await {
                Ok(0) | Err(_) => break,
                Ok(n) => buf.extend_from_slice(&part[..n]),
            }
        }
    };
    timeout(Duration::from_secs(30), head).await.ok()?;
    (!buf.is_empty()).then(|| (sock, String::from_utf8_lossy(&buf).into_owned()))
}

async fn wait_for_code(listener: TcpListener, state: &str) -> Result<String, String> {
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let v6 = TcpListener::bind(("::1", port)).await.ok();
    let deadline = Instant::now() + LOGIN_TIMEOUT;
    // 瀏覽器常會先開一條不送資料的連線，所以每條連線各自讀，不互相等
    let (tx, mut rx) = tokio::sync::mpsc::channel(8);
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        let next = async {
            tokio::select! {
                r = accept_any(&listener, v6.as_ref()) => r.map(Err),
                Some(r) = rx.recv() => Ok(Ok(r)),
            }
        };
        let (mut sock, req): (TcpStream, String) = match timeout(left, next)
            .await
            .map_err(|_| "登入逾時（5 分鐘），請再試一次".to_string())?
            .map_err(|e| e.to_string())?
        {
            Ok(r) => r,
            Err(sock) => {
                let tx = tx.clone();
                tauri::async_runtime::spawn(async move {
                    if let Some(r) = read_request(sock).await {
                        let _ = tx.send(r).await;
                    }
                });
                continue;
            }
        };
        let Some((path, params)) = req.lines().next().and_then(parse_request_line) else {
            continue;
        };
        if path != "/" {
            // 例如 /favicon.ico
            let _ = sock
                .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n")
                .await;
            continue;
        }
        let get = |k: &str| params.iter().find(|(a, _)| a == k).map(|(_, v)| v.clone());
        let result = if get("state").as_deref() != Some(state) {
            Err("登入驗證失敗（state 不符），請再試一次".to_string())
        } else if let Some(code) = get("code") {
            Ok(code)
        } else {
            let why = get("error_description").or_else(|| get("error"));
            Err(match why.as_deref() {
                Some("access_denied") => "已取消登入".to_string(),
                Some(w) => format!("登入失敗：{w}"),
                None => "登入失敗".to_string(),
            })
        };
        let page = if result.is_ok() { PAGE_OK } else { PAGE_FAIL };
        let resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{page}",
            page.len()
        );
        let _ = sock.write_all(resp.as_bytes()).await;
        let _ = sock.shutdown().await;
        return result;
    }
}

// ---------- 憑證 ----------

#[derive(Debug, Deserialize)]
struct TokenResp {
    access_token: String,
    refresh_token: Option<String>,
    expires_in: Option<u64>,
}

#[derive(Debug, Deserialize)]
struct TokenErr {
    error: Option<String>,
    error_description: Option<String>,
}

async fn token_request(
    p: &Provider,
    c: &Client,
    form: &[(&str, &str)],
) -> Result<TokenResp, String> {
    let mut form: Vec<(&str, &str)> = form.to_vec();
    form.push(("client_id", &c.id));
    if let Some(s) = &c.secret {
        form.push(("client_secret", s));
    }
    let res = http()
        .post(p.token_url)
        .form(&form)
        .send()
        .await
        .map_err(|e| format!("網路錯誤：{e}"))?;
    if !res.status().is_success() {
        let e: TokenErr = res.json().await.unwrap_or(TokenErr {
            error: None,
            error_description: None,
        });
        return Err(match e.error.as_deref() {
            Some("invalid_grant") => "登入已過期，請重新登入".into(),
            _ => format!(
                "{} 拒絕了要求：{}",
                p.name,
                e.error_description.or(e.error).unwrap_or_default()
            ),
        });
    }
    res.json().await.map_err(|e| e.to_string())
}

/// 存在認證管理員裡的資料
#[derive(Debug, Serialize, Deserialize)]
struct Saved {
    refresh_token: String,
    email: String,
    name: String,
}

fn entry(provider: &str) -> Result<keyring::Entry, String> {
    keyring::Entry::new(KEYRING_SERVICE, provider).map_err(|e| e.to_string())
}

fn load_saved(provider: &str) -> Option<Saved> {
    let s = entry(provider).ok()?.get_password().ok()?;
    serde_json::from_str(&s).ok()
}

fn store_saved(provider: &str, s: &Saved) -> Result<(), String> {
    entry(provider)?
        .set_password(&serde_json::to_string(s).map_err(|e| e.to_string())?)
        .map_err(|e| format!("無法存到系統認證管理員：{e}"))
}

/// 記憶體裡的 access token（過期前重複使用）
#[derive(Default)]
pub struct AccountState {
    access: Mutex<Option<(String, String, Instant)>>, // provider, token, 到期時間
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    provider: &'static str,
    email: String,
    name: String,
}

async fn fetch_profile(p: &Provider, token: &str) -> Result<(String, String), String> {
    #[derive(Deserialize)]
    struct G {
        email: Option<String>,
        name: Option<String>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct M {
        display_name: Option<String>,
        mail: Option<String>,
        user_principal_name: Option<String>,
    }
    let url = if p.id == "google" {
        "https://openidconnect.googleapis.com/v1/userinfo"
    } else {
        "https://graph.microsoft.com/v1.0/me"
    };
    let res = http()
        .get(url)
        .bearer_auth(token)
        .send()
        .await
        .map_err(|e| format!("網路錯誤：{e}"))?;
    if !res.status().is_success() {
        return Err(format!("讀取 {} 帳戶資料失敗（{}）", p.name, res.status()));
    }
    if p.id == "google" {
        let g: G = res.json().await.map_err(|e| e.to_string())?;
        let email = g.email.unwrap_or_default();
        Ok((email.clone(), g.name.unwrap_or(email)))
    } else {
        let m: M = res.json().await.map_err(|e| e.to_string())?;
        let email = m.mail.or(m.user_principal_name).unwrap_or_default();
        Ok((email.clone(), m.display_name.unwrap_or(email)))
    }
}

fn remember_access(state: &AccountState, provider: &str, t: &TokenResp) {
    let ttl = Duration::from_secs(t.expires_in.unwrap_or(3600).saturating_sub(120));
    *state.access.lock().unwrap() = Some((
        provider.to_string(),
        t.access_token.clone(),
        Instant::now() + ttl,
    ));
}

/// 開瀏覽器登入，完成後回傳帳戶名稱和 email
#[tauri::command]
pub async fn account_login(
    state: State<'_, AccountState>,
    provider: String,
    custom: Option<ClientOverride>,
) -> Result<Profile, String> {
    let p = find_provider(&provider)?;
    let c = client(p, &custom)?;
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| format!("無法開啟本機登入回呼：{e}"))?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let redirect = format!("http://{}:{port}", p.redirect_host);
    let verifier = random_string(64);
    let st = random_string(24);
    let url = auth_url(p, &c.id, &redirect, &st, &pkce_challenge(&verifier));
    open::that_detached(&url).map_err(|e| format!("無法開啟瀏覽器：{e}"))?;

    let code = wait_for_code(listener, &st).await?;
    let t = token_request(
        p,
        &c,
        &[
            ("grant_type", "authorization_code"),
            ("code", &code),
            ("code_verifier", &verifier),
            ("redirect_uri", &redirect),
        ],
    )
    .await?;
    let refresh = t
        .refresh_token
        .clone()
        .ok_or("沒有拿到長期憑證（refresh token），請再登入一次")?;
    let (email, name) = fetch_profile(p, &t.access_token).await?;
    store_saved(
        p.id,
        &Saved {
            refresh_token: refresh,
            email: email.clone(),
            name: name.clone(),
        },
    )?;
    remember_access(&state, p.id, &t);
    Ok(Profile {
        provider: p.id,
        email,
        name,
    })
}

/// 已登入的帳戶（從認證管理員讀，不連網）
#[tauri::command]
pub fn account_status(provider: String) -> Option<Profile> {
    let p = find_provider(&provider).ok()?;
    let s = load_saved(p.id)?;
    Some(Profile {
        provider: p.id,
        email: s.email,
        name: s.name,
    })
}

#[tauri::command]
pub fn account_logout(state: State<'_, AccountState>, provider: String) -> Result<(), String> {
    let p = find_provider(&provider)?;
    *state.access.lock().unwrap() = None;
    match entry(p.id)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(e.to_string()),
    }
}

async fn access_token(
    state: &AccountState,
    p: &Provider,
    custom: &Option<ClientOverride>,
) -> Result<String, String> {
    if let Some((prov, tok, exp)) = state.access.lock().unwrap().clone() {
        if prov == p.id && Instant::now() < exp {
            return Ok(tok);
        }
    }
    let mut saved = load_saved(p.id).ok_or("尚未登入")?;
    let c = client(p, custom)?;
    let t = token_request(
        p,
        &c,
        &[
            ("grant_type", "refresh_token"),
            ("refresh_token", &saved.refresh_token),
        ],
    )
    .await?;
    // Microsoft 每次會給新的 refresh token，要存起來
    if let Some(r) = &t.refresh_token {
        saved.refresh_token = r.clone();
        store_saved(p.id, &saved)?;
    }
    remember_access(state, p.id, &t);
    Ok(t.access_token)
}

// ---------- 雲端同步檔案 ----------

async fn google_file_id(token: &str) -> Result<Option<String>, String> {
    #[derive(Deserialize)]
    struct F {
        id: String,
    }
    #[derive(Deserialize)]
    struct L {
        files: Vec<F>,
    }
    let q = format!("name = '{SYNC_FILE}'");
    let res = http()
        .get("https://www.googleapis.com/drive/v3/files")
        .bearer_auth(token)
        .query(&[
            ("spaces", "appDataFolder"),
            ("q", q.as_str()),
            ("fields", "files(id)"),
        ])
        .send()
        .await
        .map_err(|e| format!("網路錯誤：{e}"))?;
    check(&res, "Google 雲端硬碟")?;
    let l: L = res.json().await.map_err(|e| e.to_string())?;
    Ok(l.files.into_iter().next().map(|f| f.id))
}

fn check(res: &reqwest::Response, what: &str) -> Result<(), String> {
    match res.status().as_u16() {
        200..=299 => Ok(()),
        401 => Err("登入已過期，請重新登入".into()),
        403 => Err(format!(
            "{what} 拒絕存取：請登出後重新登入並允許存取 App 資料"
        )),
        s => Err(format!("{what} 回應錯誤（{s}）")),
    }
}

/// 上傳同步資料（整份覆蓋）
#[tauri::command]
pub async fn cloud_upload(
    state: State<'_, AccountState>,
    provider: String,
    custom: Option<ClientOverride>,
    data: String,
) -> Result<(), String> {
    if data.len() > 5_000_000 {
        return Err("同步資料太大（上限 5 MB）".into());
    }
    let p = find_provider(&provider)?;
    let token = access_token(&state, p, &custom).await?;
    if p.id == "google" {
        let id = match google_file_id(&token).await? {
            Some(id) => id,
            None => {
                #[derive(Deserialize)]
                struct F {
                    id: String,
                }
                let res = http()
                    .post("https://www.googleapis.com/drive/v3/files")
                    .bearer_auth(&token)
                    .json(&serde_json::json!({ "name": SYNC_FILE, "parents": ["appDataFolder"] }))
                    .send()
                    .await
                    .map_err(|e| format!("網路錯誤：{e}"))?;
                check(&res, "Google 雲端硬碟")?;
                res.json::<F>().await.map_err(|e| e.to_string())?.id
            }
        };
        let res = http()
            .patch(format!(
                "https://www.googleapis.com/upload/drive/v3/files/{id}?uploadType=media"
            ))
            .bearer_auth(&token)
            .header("Content-Type", "application/json")
            .body(data)
            .send()
            .await
            .map_err(|e| format!("網路錯誤：{e}"))?;
        check(&res, "Google 雲端硬碟")
    } else {
        let res = http()
            .put(format!(
                "https://graph.microsoft.com/v1.0/me/drive/special/approot:/{SYNC_FILE}:/content"
            ))
            .bearer_auth(&token)
            .header("Content-Type", "application/json")
            .body(data)
            .send()
            .await
            .map_err(|e| format!("網路錯誤：{e}"))?;
        check(&res, "OneDrive")
    }
}

/// 下載同步資料；雲端還沒有資料時回傳 None
#[tauri::command]
pub async fn cloud_download(
    state: State<'_, AccountState>,
    provider: String,
    custom: Option<ClientOverride>,
) -> Result<Option<String>, String> {
    let p = find_provider(&provider)?;
    let token = access_token(&state, p, &custom).await?;
    let res = if p.id == "google" {
        let Some(id) = google_file_id(&token).await? else {
            return Ok(None);
        };
        http()
            .get(format!(
                "https://www.googleapis.com/drive/v3/files/{id}?alt=media"
            ))
            .bearer_auth(&token)
            .send()
            .await
    } else {
        http()
            .get(format!(
                "https://graph.microsoft.com/v1.0/me/drive/special/approot:/{SYNC_FILE}:/content"
            ))
            .bearer_auth(&token)
            .send()
            .await
    }
    .map_err(|e| format!("網路錯誤：{e}"))?;
    if res.status().as_u16() == 404 {
        return Ok(None);
    }
    check(
        &res,
        if p.id == "google" {
            "Google 雲端硬碟"
        } else {
            "OneDrive"
        },
    )?;
    res.text().await.map(Some).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkce_matches_rfc7636_example() {
        assert_eq!(
            pkce_challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
        assert_eq!(base64url(b"f"), "Zg");
        assert_eq!(base64url(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn parses_callback() {
        let (path, q) =
            parse_request_line("GET /?code=4%2F0Ab_c%2Bd&state=xyz&scope=a+b HTTP/1.1").unwrap();
        assert_eq!(path, "/");
        assert_eq!(q[0], ("code".into(), "4/0Ab_c+d".into()));
        assert_eq!(q[1], ("state".into(), "xyz".into()));
        assert_eq!(q[2], ("scope".into(), "a b".into()));
        let (path, _) = parse_request_line("GET /favicon.ico HTTP/1.1").unwrap();
        assert_eq!(path, "/favicon.ico");
    }

    #[test]
    fn builds_auth_url() {
        let u = auth_url(&GOOGLE, "cid", "http://127.0.0.1:5555", "st", "ch");
        assert!(u.starts_with("https://accounts.google.com/o/oauth2/v2/auth?client_id=cid"));
        assert!(u.contains("redirect_uri=http%3A%2F%2F127.0.0.1%3A5555"));
        assert!(u.contains("code_challenge_method=S256"));
        assert!(u.contains("access_type=offline"));
        assert!(u.contains("drive.appdata"));
    }

    #[test]
    fn missing_client_id_is_explained() {
        let custom = Some(ClientOverride {
            client_id: Some("  ".into()),
            client_secret: None,
        });
        if MICROSOFT.builtin_id.is_none() {
            let err = client(&MICROSOFT, &custom).err().unwrap();
            assert!(err.contains("用戶端 ID"));
        }
        let custom = Some(ClientOverride {
            client_id: Some("abc".into()),
            client_secret: None,
        });
        assert_eq!(client(&MICROSOFT, &custom).unwrap().id, "abc");
    }

    #[test]
    fn local_callback_receives_code() {
        tauri::async_runtime::block_on(async {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let port = listener.local_addr().unwrap().port();
            let browser = tauri::async_runtime::spawn(async move {
                // 瀏覽器常常先要 favicon
                let mut s = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
                s.write_all(b"GET /favicon.ico HTTP/1.1\r\n\r\n")
                    .await
                    .unwrap();
                let mut s = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
                s.write_all(b"GET /?state=good&code=abc%2F123 HTTP/1.1\r\nHost: x\r\n\r\n")
                    .await
                    .unwrap();
                let mut page = String::new();
                s.read_to_string(&mut page).await.unwrap();
                page
            });
            let code = wait_for_code(listener, "good").await.unwrap();
            assert_eq!(code, "abc/123");
            assert!(browser.await.unwrap().contains("登入成功"));
        });
    }

    #[test]
    fn local_callback_rejects_wrong_state_and_cancel() {
        tauri::async_runtime::block_on(async {
            for (req, want) in [
                ("GET /?state=bad&code=x HTTP/1.1", "state"),
                ("GET /?state=good&error=access_denied HTTP/1.1", "已取消"),
            ] {
                let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
                let port = listener.local_addr().unwrap().port();
                let req = format!("{req}\r\n\r\n");
                tauri::async_runtime::spawn(async move {
                    let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port))
                        .await
                        .unwrap();
                    s.write_all(req.as_bytes()).await.unwrap();
                    let mut sink = Vec::new();
                    let _ = s.read_to_end(&mut sink).await;
                });
                let err = wait_for_code(listener, "good").await.unwrap_err();
                assert!(err.contains(want), "{err}");
            }
        });
    }

    #[test]
    fn percent_decode_survives_odd_input() {
        assert_eq!(percent_decode("a%2Fb+c"), "a/b c");
        assert_eq!(percent_decode("%中a%2"), "%中a%2");
    }

    #[test]
    fn idle_connection_does_not_block_login() {
        tauri::async_runtime::block_on(async {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let port = listener.local_addr().unwrap().port();
            tauri::async_runtime::spawn(async move {
                let _idle = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
                tokio::time::sleep(Duration::from_millis(100)).await;
                let mut s = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
                s.write_all(b"GET /?state=good&co").await.unwrap(); // 分兩次送
                tokio::time::sleep(Duration::from_millis(50)).await;
                s.write_all(b"de=abc HTTP/1.1\r\n\r\n").await.unwrap();
                tokio::time::sleep(Duration::from_secs(5)).await;
            });
            let code = timeout(Duration::from_secs(3), wait_for_code(listener, "good")).await;
            assert_eq!(code.unwrap().unwrap(), "abc");
        });
    }
}
