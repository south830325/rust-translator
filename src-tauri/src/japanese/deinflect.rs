//! 日文活用還原：把「食べなかった」還原成「食べる」，查辭典才找得到。
//! 規則是依日文文法自己整理的（不是從其他程式複製），只涵蓋常見的活用。
//!
//! 每條規則：結尾 `from` 換成 `to`；目前這個形態的種類要在 `need` 裡（原文本身什麼都可以），
//! 還原後的種類是 `out`。同一個字可以連續套用多條規則（最多 MAX_DEPTH 層）。

pub const ANY: u16 = 0; // 原文：還沒套用規則
pub const V1: u16 = 1; // 一段動詞
pub const V5: u16 = 2; // 五段動詞
pub const VS: u16 = 4; // サ變（する）
pub const VK: u16 = 8; // カ變（来る）
pub const ADJI: u16 = 16; // い形容詞（ない、たい 也照 い形容詞變化）
pub const TE: u16 = 32; // て形（ている、てしまう 還原後）
pub const MASU: u16 = 64; // ます形

const MAX_DEPTH: usize = 5;

struct Rule {
    from: &'static str,
    to: &'static str,
    need: u16,
    out: u16,
    /// 給使用者看的說明，例如「過去」「否定」
    name: &'static str,
}

const fn r(from: &'static str, to: &'static str, need: u16, out: u16, name: &'static str) -> Rule {
    Rule {
        from,
        to,
        need,
        out,
        name,
    }
}

/// 五段動詞的語尾：（う段, い段, あ段, え段, お段, て形, た形）
const GODAN: &[(&str, &str, &str, &str, &str, &str, &str)] = &[
    ("う", "い", "わ", "え", "お", "って", "った"),
    ("く", "き", "か", "け", "こ", "いて", "いた"),
    ("ぐ", "ぎ", "が", "げ", "ご", "いで", "いだ"),
    ("す", "し", "さ", "せ", "そ", "して", "した"),
    ("つ", "ち", "た", "て", "と", "って", "った"),
    ("ぬ", "に", "な", "ね", "の", "んで", "んだ"),
    ("ぶ", "び", "ば", "べ", "ぼ", "んで", "んだ"),
    ("む", "み", "ま", "め", "も", "んで", "んだ"),
    ("る", "り", "ら", "れ", "ろ", "って", "った"),
];

fn rules() -> &'static [Rule] {
    use std::sync::OnceLock;
    static RULES: OnceLock<Vec<Rule>> = OnceLock::new();
    RULES.get_or_init(build_rules)
}

fn build_rules() -> Vec<Rule> {
    let mut v = vec![
        // ---- 一段動詞 ----
        r("た", "る", ANY, V1, "過去"),
        r("て", "る", ANY | TE, V1, "て形"),
        r("ない", "る", ADJI, V1, "否定"),
        r("ます", "る", MASU, V1, "禮貌"),
        r("たい", "る", ADJI, V1, "想要"),
        r("られる", "る", V1, V1, "被動／可能"),
        r("させる", "る", V1, V1, "使役"),
        r("よう", "る", ANY, V1, "意向"),
        r("れば", "る", ANY, V1, "假定"),
        r("ろ", "る", ANY, V1, "命令"),
        r("ず", "る", ANY, V1, "否定"),
        r("ながら", "る", ANY, V1, "一邊"),
        // ---- サ變、カ變 ----
        r("した", "する", ANY, VS, "過去"),
        r("して", "する", ANY | TE, VS, "て形"),
        r("しない", "する", ADJI, VS, "否定"),
        r("します", "する", MASU, VS, "禮貌"),
        r("したい", "する", ADJI, VS, "想要"),
        r("される", "する", V1, VS, "被動"),
        r("させる", "する", V1, VS, "使役"),
        r("できる", "する", V1, VS, "可能"),
        r("しよう", "する", ANY, VS, "意向"),
        r("すれば", "する", ANY, VS, "假定"),
        r("しろ", "する", ANY, VS, "命令"),
        r("きた", "くる", ANY, VK, "過去"),
        r("きて", "くる", ANY | TE, VK, "て形"),
        r("こない", "くる", ADJI, VK, "否定"),
        r("きます", "くる", MASU, VK, "禮貌"),
        r("こられる", "くる", V1, VK, "被動／可能"),
        r("こよう", "くる", ANY, VK, "意向"),
        r("くれば", "くる", ANY, VK, "假定"),
        r("来た", "来る", ANY, VK, "過去"),
        r("来て", "来る", ANY | TE, VK, "て形"),
        r("来ない", "来る", ADJI, VK, "否定"),
        r("来ます", "来る", MASU, VK, "禮貌"),
        // 行く 的て形、た形是例外
        r("いった", "いく", ANY, V5, "過去"),
        r("いって", "いく", ANY | TE, V5, "て形"),
        r("行った", "行く", ANY, V5, "過去"),
        r("行って", "行く", ANY | TE, V5, "て形"),
        // ---- い形容詞 ----
        r("かった", "い", ANY | ADJI, ADJI, "過去"),
        r("くない", "い", ANY | ADJI, ADJI, "否定"),
        r("くて", "い", ANY | ADJI, ADJI, "て形"),
        r("く", "い", ANY | ADJI, ADJI, "副詞"),
        r("ければ", "い", ANY | ADJI, ADJI, "假定"),
        r("さ", "い", ANY, ADJI, "名詞化"),
        r("そう", "い", ANY, ADJI, "看起來"),
        r("すぎる", "い", V1, ADJI, "太…"),
        // ---- ます形 ----
        r("ました", "ます", ANY, MASU, "過去"),
        r("ません", "ます", ANY, MASU, "否定"),
        r("ませんでした", "ます", ANY, MASU, "否定過去"),
        r("ましょう", "ます", ANY, MASU, "意向"),
        r("まして", "ます", ANY | TE, MASU, "て形"),
        // ---- 補助動詞：ている、てしまう… ----
        r("ている", "て", V1, TE, "進行"),
        r("てる", "て", V1, TE, "進行"),
        r("でいる", "で", V1, TE, "進行"),
        r("でる", "で", V1, TE, "進行"),
        r("てしまう", "て", V5, TE, "完了"),
        r("でしまう", "で", V5, TE, "完了"),
        r("ちゃう", "て", V5, TE, "完了"),
        r("じゃう", "で", V5, TE, "完了"),
        r("てある", "て", V5, TE, "狀態"),
        r("ておく", "て", V5, TE, "預先"),
        r("てくる", "て", VK, TE, ""),
        r("ていく", "て", V5, TE, ""),
        r("てみる", "て", V1, TE, "試試"),
        r("てください", "て", ANY, TE, "請"),
        r("ないで", "ない", ANY | TE, ADJI, "不要"),
        r("なくて", "ない", ANY | TE, ADJI, "て形"),
        r("なければ", "ない", ANY, ADJI, "假定"),
    ];
    for &(u, i, a, e, o, te, ta) in GODAN {
        let s = |x: &str, end: &str| -> &'static str {
            Box::leak(format!("{x}{end}").into_boxed_str())
        };
        v.extend([
            r(ta, u, ANY, V5, "過去"),
            r(te, u, ANY | TE, V5, "て形"),
            r(s(a, "ない"), u, ADJI, V5, "否定"),
            r(s(a, "ず"), u, ANY, V5, "否定"),
            r(s(i, "ます"), u, MASU, V5, "禮貌"),
            r(s(i, "たい"), u, ADJI, V5, "想要"),
            r(s(i, "ながら"), u, ANY, V5, "一邊"),
            r(s(a, "れる"), u, V1, V5, "被動"),
            r(s(a, "せる"), u, V1, V5, "使役"),
            r(s(e, "る"), u, V1, V5, "可能"),
            r(s(e, "ば"), u, ANY, V5, "假定"),
            r(e, u, ANY, V5, "命令"),
            r(s(o, "う"), u, ANY, V5, "意向"),
        ]);
    }
    v
}

/// 一個可能的原形：文字、種類、套用過的規則說明（由外到內）
#[derive(Debug, Clone, PartialEq)]
pub struct Form {
    pub text: String,
    pub kind: u16,
    pub reasons: Vec<&'static str>,
}

/// 列出所有可能的原形（含原文本身，kind = ANY）
pub fn deinflect(word: &str) -> Vec<Form> {
    let mut out = vec![Form {
        text: word.to_string(),
        kind: ANY,
        reasons: vec![],
    }];
    let mut i = 0;
    while i < out.len() {
        let cur = out[i].clone();
        i += 1;
        if cur.reasons.len() >= MAX_DEPTH {
            continue;
        }
        for rule in rules() {
            let ok = cur.kind == ANY || cur.kind & rule.need != 0;
            if !ok || !cur.text.ends_with(rule.from) {
                continue;
            }
            let stem = &cur.text[..cur.text.len() - rule.from.len()];
            // 整個字被換掉只允許不規則動詞（する、来る、行く）
            if stem.is_empty() && rule.to.chars().count() < 2 {
                continue;
            }
            let text = format!("{stem}{}", rule.to);
            if out.iter().any(|f| f.text == text && f.kind == rule.out) {
                continue;
            }
            let mut reasons = cur.reasons.clone();
            if !rule.name.is_empty() {
                reasons.push(rule.name);
            }
            out.push(Form {
                text,
                kind: rule.out,
                reasons,
            });
        }
    }
    out
}

/// 辭典的詞性代碼符不符合還原出來的種類
pub fn pos_matches(kind: u16, pos: &[String]) -> bool {
    if kind == ANY {
        return true;
    }
    pos.iter().any(|p| {
        (kind & V1 != 0 && p.starts_with("v1"))
            || (kind & V5 != 0 && p.starts_with("v5"))
            || (kind & VS != 0 && p.starts_with("vs"))
            || (kind & VK != 0 && p == "vk")
            || (kind & ADJI != 0 && p.starts_with("adj-i"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn has(word: &str, base: &str, kind: u16) -> bool {
        deinflect(word)
            .iter()
            .any(|f| f.text == base && f.kind & kind != 0)
    }

    #[test]
    fn common_forms() {
        assert!(has("食べなかった", "食べる", V1));
        assert!(has("食べています", "食べる", V1));
        assert!(has("書きました", "書く", V5));
        assert!(has("読んでいる", "読む", V5));
        assert!(has("行って", "行く", V5));
        assert!(has("勉強しました", "勉強する", VS));
        assert!(has("来なかった", "来る", VK));
        assert!(has("高かった", "高い", ADJI));
        assert!(has("高くない", "高い", ADJI));
        assert!(has("飲みたい", "飲む", V5));
        assert!(has("話せる", "話す", V5));
        assert!(has("言われた", "言う", V5));
        assert!(has("買わない", "買う", V5));
        assert!(has("忘れてしまった", "忘れる", V1));
        assert!(has("待って", "待つ", V5));
    }

    #[test]
    fn reasons_are_recorded() {
        let f = deinflect("食べなかった")
            .into_iter()
            .find(|f| f.text == "食べる" && f.kind == V1)
            .unwrap();
        assert_eq!(f.reasons, vec!["過去", "否定"]);
    }

    #[test]
    fn pos_filter() {
        let v = |s: &[&str]| s.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert!(pos_matches(V1, &v(&["v1", "vt"])));
        assert!(pos_matches(V5, &v(&["v5k-s"])));
        assert!(!pos_matches(V5, &v(&["n"])));
        assert!(pos_matches(ANY, &v(&["n"])));
        assert!(pos_matches(ADJI, &v(&["adj-ix"])));
    }
}
