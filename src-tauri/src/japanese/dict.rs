//! 日文辭典：JMdict（EDRDG，CC BY-SA 4.0）。第一次使用時下載官方檔案，
//! 轉成精簡格式存在 app_data/dict/jmdict.tsv，之後完全離線查詢。

use super::deinflect::{deinflect, pos_matches, ANY};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// 一個辭典條目
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Entry {
    pub kebs: Vec<String>,
    pub rebs: Vec<String>,
    pub common: bool,
    pub senses: Vec<Sense>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Sense {
    pub pos: Vec<String>,
    pub gloss: Vec<String>,
}

// ---------- 解析官方 JMdict XML ----------
// JMdict 每個元素都在自己的一行（<keb>…</keb>），逐行讀就夠了，不需要完整的 XML 解析器。

fn inner<'a>(line: &'a str, tag: &str) -> Option<&'a str> {
    let open = format!("<{tag}");
    let close = format!("</{tag}>");
    let rest = line.trim().strip_prefix(&open)?;
    let start = rest.find('>')? + 1;
    let end = rest.rfind(&close)?;
    (start <= end).then(|| &rest[start..end])
}

fn unescape(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

/// &adj-na; → adj-na
fn entity(s: &str) -> String {
    s.trim()
        .trim_start_matches('&')
        .trim_end_matches(';')
        .to_string()
}

const COMMON: &[&str] = &["ichi1", "news1", "spec1", "spec2", "gai1"];

pub fn parse_jmdict(xml: &str) -> Vec<Entry> {
    let mut out = Vec::new();
    let mut cur: Option<Entry> = None;
    let mut sense: Option<Sense> = None;
    let mut last_pos: Vec<String> = Vec::new();
    for line in xml.lines() {
        let t = line.trim();
        if t == "<entry>" {
            cur = Some(Entry::default());
            last_pos.clear();
            continue;
        }
        let Some(e) = cur.as_mut() else { continue };
        if t == "</entry>" {
            if let Some(s) = sense.take() {
                e.senses.push(s);
            }
            if let Some(e) = cur.take() {
                if !e.rebs.is_empty() && !e.senses.is_empty() {
                    out.push(e);
                }
            }
        } else if t == "<sense>" {
            sense = Some(Sense::default());
        } else if t == "</sense>" {
            if let Some(mut s) = sense.take() {
                // 沒寫詞性的意思沿用上一個意思的詞性
                if s.pos.is_empty() {
                    s.pos = last_pos.clone();
                } else {
                    last_pos = s.pos.clone();
                }
                if !s.gloss.is_empty() {
                    e.senses.push(s);
                }
            }
        } else if let Some(v) = inner(t, "keb") {
            e.kebs.push(unescape(v));
        } else if let Some(v) = inner(t, "reb") {
            e.rebs.push(unescape(v));
        } else if let Some(v) = inner(t, "ke_pri").or_else(|| inner(t, "re_pri")) {
            if COMMON.contains(&v) {
                e.common = true;
            }
        } else if let Some(s) = sense.as_mut() {
            if let Some(v) = inner(t, "pos") {
                s.pos.push(entity(v));
            } else if let Some(v) = inner(t, "gloss") {
                s.gloss.push(unescape(v));
            }
        }
    }
    out
}

// ---------- 解析 jmdict-simplified 的 JSON（同一份 JMdict，GitHub 上的轉檔）----------

#[derive(Deserialize)]
struct JsonDict {
    words: Vec<JsonWord>,
}
#[derive(Deserialize)]
struct JsonWord {
    #[serde(default)]
    kanji: Vec<JsonForm>,
    #[serde(default)]
    kana: Vec<JsonForm>,
    #[serde(default)]
    sense: Vec<JsonSense>,
}
#[derive(Deserialize)]
struct JsonForm {
    text: String,
    #[serde(default)]
    common: bool,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct JsonSense {
    #[serde(default)]
    part_of_speech: Vec<String>,
    #[serde(default)]
    gloss: Vec<JsonGloss>,
}
#[derive(Deserialize)]
struct JsonGloss {
    text: String,
}

pub fn parse_json(json: &[u8]) -> Result<Vec<Entry>, String> {
    let d: JsonDict = serde_json::from_slice(json).map_err(|e| format!("辭典檔案格式不對：{e}"))?;
    Ok(d.words
        .into_iter()
        .map(|w| {
            let common = w.kanji.iter().chain(&w.kana).any(|f| f.common);
            let mut last: Vec<String> = Vec::new();
            let mut senses = Vec::new();
            for s in w.sense {
                if !s.part_of_speech.is_empty() {
                    last = s.part_of_speech;
                }
                let gloss: Vec<String> = s.gloss.into_iter().map(|g| g.text).collect();
                if !gloss.is_empty() {
                    senses.push(Sense {
                        pos: last.clone(),
                        gloss,
                    });
                }
            }
            Entry {
                kebs: w.kanji.into_iter().map(|f| f.text).collect(),
                rebs: w.kana.into_iter().map(|f| f.text).collect(),
                common,
                senses,
            }
        })
        .filter(|e| !e.rebs.is_empty() && !e.senses.is_empty())
        .collect())
}

/// 從 tar 取出第一個 .json 檔的內容
pub fn tar_json(tar: &[u8]) -> Option<&[u8]> {
    let mut at = 0;
    while let Some(head) = tar.get(at..at + 512) {
        if head[0] == 0 {
            return None; // 結尾
        }
        let field = |r: std::ops::Range<usize>| {
            String::from_utf8_lossy(&head[r])
                .trim_matches(['\0', ' '])
                .to_string()
        };
        let size = usize::from_str_radix(&field(124..136), 8).ok()?;
        let start = at + 512;
        if matches!(head[156], 0 | b'0') && field(0..100).ends_with(".json") {
            return tar.get(start..start.checked_add(size)?);
        }
        at = start.checked_add(size.div_ceil(512).checked_mul(512)?)?;
    }
    None
}

// ---------- 精簡格式（一行一個條目）----------
// 漢字;… \t 讀音;… \t 常用(0/1) \t 意思1 \x1f 意思2 …；意思 = 詞性,… \x1e 釋義 \x1d 釋義…

fn clean(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

pub fn to_tsv(entries: &[Entry]) -> String {
    let mut out = String::new();
    for e in entries {
        let senses: Vec<String> = e
            .senses
            .iter()
            .map(|s| {
                let gloss: Vec<String> = s.gloss.iter().map(|g| clean(g)).collect();
                format!("{}\x1e{}", s.pos.join(","), gloss.join("\x1d"))
            })
            .collect();
        let kebs: Vec<String> = e.kebs.iter().map(|k| clean(k)).collect();
        let rebs: Vec<String> = e.rebs.iter().map(|k| clean(k)).collect();
        out.push_str(&format!(
            "{}\t{}\t{}\t{}\n",
            kebs.join(";"),
            rebs.join(";"),
            u8::from(e.common),
            senses.join("\x1f")
        ));
    }
    out
}

fn split_list(s: &str, sep: char) -> Vec<String> {
    if s.is_empty() {
        vec![]
    } else {
        s.split(sep).map(String::from).collect()
    }
}

pub fn from_tsv(tsv: &str) -> Vec<Entry> {
    tsv.lines()
        .filter_map(|line| {
            let mut f = line.split('\t');
            let kebs = split_list(f.next()?, ';');
            let rebs = split_list(f.next()?, ';');
            let common = f.next()? == "1";
            let senses = f
                .next()?
                .split('\x1f')
                .filter_map(|s| {
                    let (pos, gloss) = s.split_once('\x1e')?;
                    Some(Sense {
                        pos: split_list(pos, ','),
                        gloss: split_list(gloss, '\x1d'),
                    })
                })
                .collect();
            Some(Entry {
                kebs,
                rebs,
                common,
                senses,
            })
        })
        .collect()
}

// ---------- 查詢 ----------

pub struct Dict {
    entries: Vec<Entry>,
    index: HashMap<String, Vec<u32>>,
}

/// 查詢結果（給前端顯示）
#[derive(Serialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Hit {
    /// 主要寫法（第一個漢字寫法，沒有就是讀音）
    pub word: String,
    pub reading: String,
    /// 其他寫法
    pub forms: Vec<String>,
    pub common: bool,
    pub senses: Vec<HitSense>,
    /// 原文裡對到的部分（例如「食べなかった」）
    pub matched: String,
    /// 活用說明，例如「過去 · 否定」；原形就是空字串
    pub inflection: String,
}

#[derive(Serialize, Debug, Clone)]
pub struct HitSense {
    pub pos: String,
    pub gloss: String,
}

/// 常見詞性代碼 → 中文
fn pos_label(code: &str) -> &str {
    match code {
        "n" => "名詞",
        "n-suf" => "名詞後綴",
        "n-pref" => "名詞前綴",
        "pn" => "代名詞",
        "adj-i" | "adj-ix" => "い形容詞",
        "adj-na" => "な形容詞",
        "adj-no" => "の形容詞",
        "adj-pn" => "連體詞",
        "adj-t" => "タル形容詞",
        "adv" => "副詞",
        "adv-to" => "副詞（と）",
        "aux" | "aux-v" => "助動詞",
        "aux-adj" => "補助形容詞",
        "conj" => "接續詞",
        "cop" => "繫詞",
        "ctr" => "量詞",
        "exp" => "慣用語",
        "int" => "感嘆詞",
        "num" => "數詞",
        "pref" => "前綴",
        "suf" => "後綴",
        "prt" => "助詞",
        "vs" | "vs-s" | "vs-i" => "する動詞",
        "vk" => "カ變動詞",
        "vt" => "他動詞",
        "vi" => "自動詞",
        "v1" | "v1-s" => "一段動詞",
        c if c.starts_with("v5") => "五段動詞",
        c if c.starts_with("vz") => "ザ變動詞",
        _ => code,
    }
}

const MAX_MATCH: usize = 16;
const MAX_HITS: usize = 12;

impl Dict {
    pub fn new(entries: Vec<Entry>) -> Self {
        let mut index: HashMap<String, Vec<u32>> = HashMap::new();
        for (i, e) in entries.iter().enumerate() {
            for k in e.kebs.iter().chain(&e.rebs) {
                let ids = index.entry(k.clone()).or_default();
                if !ids.contains(&(i as u32)) {
                    ids.push(i as u32);
                }
            }
        }
        Dict { entries, index }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// 查 text 開頭的詞：從最長的開頭往短的試，每個長度都先還原活用。
    /// 回傳最長對到的那一組（常用詞排前面）。
    pub fn lookup(&self, text: &str) -> Vec<Hit> {
        let chars: Vec<char> = text.trim().chars().take(MAX_MATCH).collect();
        let mut hits: Vec<Hit> = Vec::new();
        let mut seen: Vec<u32> = Vec::new();
        for len in (1..=chars.len()).rev() {
            let surface: String = chars[..len].iter().collect();
            for form in deinflect(&surface) {
                let candidates = self.candidates(&form.text, form.kind);
                for (id, stem_vs) in candidates {
                    if seen.contains(&id) {
                        continue;
                    }
                    let e = &self.entries[id as usize];
                    let kind = if stem_vs {
                        super::deinflect::VS
                    } else {
                        form.kind
                    };
                    let senses: Vec<&Sense> = e
                        .senses
                        .iter()
                        .filter(|s| kind == ANY || pos_matches(kind, &s.pos))
                        .collect();
                    if senses.is_empty() {
                        continue;
                    }
                    seen.push(id);
                    hits.push(self.hit(e, &senses, &surface, &form.reasons));
                }
            }
            // 找到的最長一組就停（再短的通常是這個詞的一部分）
            if !hits.is_empty() {
                break;
            }
        }
        hits.sort_by_key(|h| !h.common);
        hits.truncate(MAX_HITS);
        hits
    }

    /// 字串 → 條目；「勉強する」這種 サ變動詞 辭典只收「勉強」，要另外找
    fn candidates(&self, text: &str, kind: u16) -> Vec<(u32, bool)> {
        let mut out: Vec<(u32, bool)> = self
            .index
            .get(text)
            .map(|ids| ids.iter().map(|&i| (i, false)).collect())
            .unwrap_or_default();
        if kind & super::deinflect::VS != 0 {
            if let Some(stem) = text.strip_suffix("する").filter(|s| !s.is_empty()) {
                if let Some(ids) = self.index.get(stem) {
                    out.extend(ids.iter().map(|&i| (i, true)));
                }
            }
        }
        out
    }

    fn hit(&self, e: &Entry, senses: &[&Sense], surface: &str, reasons: &[&str]) -> Hit {
        let word = e
            .kebs
            .first()
            .or(e.rebs.first())
            .cloned()
            .unwrap_or_default();
        let reading = if e.kebs.is_empty() {
            String::new()
        } else {
            e.rebs[0].clone()
        };
        let forms = e.kebs.iter().skip(1).take(4).cloned().collect();
        // 規則是由外往內套用，顯示時倒過來（先原形的變化）
        let inflection = reasons
            .iter()
            .rev()
            .cloned()
            .collect::<Vec<_>>()
            .join(" · ");
        Hit {
            word,
            reading,
            forms,
            common: e.common,
            senses: senses
                .iter()
                .take(8)
                .map(|s| {
                    let mut labels: Vec<&str> = Vec::new();
                    for p in &s.pos {
                        let l = pos_label(p);
                        if !labels.contains(&l) {
                            labels.push(l);
                        }
                    }
                    HitSense {
                        pos: labels.join("、"),
                        gloss: s.gloss.join("; "),
                    }
                })
                .collect(),
            matched: surface.to_string(),
            inflection,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE JMdict [
<!ENTITY v1 "Ichidan verb">
]>
<JMdict>
<entry>
<ent_seq>1358280</ent_seq>
<k_ele>
<keb>食べる</keb>
<ke_pri>ichi1</ke_pri>
</k_ele>
<k_ele>
<keb>喰べる</keb>
</k_ele>
<r_ele>
<reb>たべる</reb>
<re_pri>ichi1</re_pri>
</r_ele>
<sense>
<pos>&v1;</pos>
<pos>&vt;</pos>
<gloss>to eat</gloss>
</sense>
<sense>
<gloss>to live on (e.g. a salary)</gloss>
<gloss>to live off &amp; subsist on</gloss>
</sense>
</entry>
<entry>
<ent_seq>1</ent_seq>
<k_ele>
<keb>勉強</keb>
</k_ele>
<r_ele>
<reb>べんきょう</reb>
</r_ele>
<sense>
<pos>&n;</pos>
<pos>&vs;</pos>
<gloss>study</gloss>
</sense>
</entry>
<entry>
<ent_seq>2</ent_seq>
<k_ele>
<keb>食</keb>
</k_ele>
<r_ele>
<reb>しょく</reb>
</r_ele>
<sense>
<pos>&n;</pos>
<gloss>food</gloss>
</sense>
</entry>
</JMdict>
"#;

    #[test]
    fn parses_and_roundtrips() {
        let e = parse_jmdict(SAMPLE);
        assert_eq!(e.len(), 3);
        assert_eq!(e[0].kebs, vec!["食べる", "喰べる"]);
        assert!(e[0].common);
        assert_eq!(e[0].senses[1].pos, vec!["v1", "vt"]); // 沿用上一個詞性
        assert_eq!(e[0].senses[1].gloss[1], "to live off & subsist on");
        assert_eq!(from_tsv(&to_tsv(&e)), e);
    }

    #[test]
    fn looks_up_inflected_words() {
        let d = Dict::new(parse_jmdict(SAMPLE));
        let h = d.lookup("食べなかったよ");
        assert_eq!(h[0].word, "食べる");
        assert_eq!(h[0].reading, "たべる");
        assert_eq!(h[0].matched, "食べなかった");
        assert_eq!(h[0].inflection, "否定 · 過去");
        assert_eq!(h[0].senses[0].pos, "一段動詞、他動詞");

        let h = d.lookup("勉強しました");
        assert_eq!(h[0].word, "勉強");
        assert_eq!(h[0].matched, "勉強しました");

        // 沒有更長的對應時找最長的開頭
        assert_eq!(d.lookup("食パン")[0].word, "食");
        assert!(d.lookup("xyz").is_empty());
    }

    #[test]
    fn json_inside_tar_gives_same_entries() {
        let json = r#"{"version":"3","words":[{"id":"1358280",
          "kanji":[{"common":true,"text":"食べる","tags":[]},{"common":false,"text":"喰べる","tags":[]}],
          "kana":[{"common":true,"text":"たべる","tags":[],"appliesToKanji":["*"]}],
          "sense":[{"partOfSpeech":["v1","vt"],"gloss":[{"lang":"eng","gender":null,"type":null,"text":"to eat"}]},
                   {"partOfSpeech":[],"gloss":[{"lang":"eng","text":"to live on"}]}]}]}"#;
        let file = |name: &str, kind: u8, body: &[u8]| {
            let mut h = vec![0u8; 512];
            h[..name.len()].copy_from_slice(name.as_bytes());
            let size = format!("{:011o}", body.len());
            h[124..135].copy_from_slice(size.as_bytes());
            h[156] = kind;
            h.extend_from_slice(body);
            h.resize(512 + body.len().div_ceil(512) * 512, 0);
            h
        };
        let mut tar = file("pax.json", b'x', b"11 path=a\n");
        tar.extend(file("jmdict-eng.json", b'0', json.as_bytes()));
        tar.resize(tar.len() + 1024, 0);
        let e = parse_json(tar_json(&tar).unwrap()).unwrap();
        assert_eq!(e[0].kebs, vec!["食べる", "喰べる"]);
        assert!(e[0].common);
        assert_eq!(e[0].senses[1].pos, vec!["v1", "vt"]);
        assert!(tar_json(&tar[..600]).is_none());
        assert_eq!(Dict::new(e).lookup("食べました")[0].word, "食べる");
    }
}
