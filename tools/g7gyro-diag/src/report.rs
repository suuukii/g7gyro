use serde::Serialize;
use serde_json::Value;
use std::fmt::Write;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Pass,
    Fail,
    Info,
    Skipped,
}

impl Status {
    pub fn from_ok(ok: bool) -> Self {
        if ok { Self::Pass } else { Self::Fail }
    }

    fn icon(self) -> &'static str {
        match self {
            Self::Pass => "✅",
            Self::Fail => "❌",
            Self::Info => "ℹ️",
            Self::Skipped => "⏭️",
        }
    }
}

#[derive(Debug, Serialize)]
pub struct Check {
    /// Connection under test, such as "cabo".
    pub link: String,
    pub id: &'static str,
    pub title: String,
    pub status: Status,
    pub detail: String,
    #[serde(skip_serializing_if = "Value::is_null")]
    pub data: Value,
}

/// Answer to one of the project's open hardware questions.
#[derive(Debug, Serialize)]
pub struct Answer {
    pub link: String,
    pub question: &'static str,
    pub answer: String,
}

#[derive(Debug, Default, Serialize)]
pub struct Report {
    pub schema: u32,
    pub checks: Vec<Check>,
    pub answers: Vec<Answer>,
    #[serde(skip)]
    link: String,
}

impl Report {
    pub fn new() -> Self {
        Self { schema: 1, link: "geral".into(), ..Default::default() }
    }

    pub fn set_link(&mut self, link: &str) {
        self.link = link.into();
    }

    pub fn check(
        &mut self,
        id: &'static str,
        title: impl Into<String>,
        status: Status,
        detail: impl Into<String>,
        data: Value,
    ) {
        let (title, detail) = (title.into(), detail.into());
        println!("  {} {title}: {detail}", status.icon());
        self.checks.push(Check { link: self.link.clone(), id, title, status, detail, data });
    }

    pub fn answer(&mut self, question: &'static str, answer: impl Into<String>) {
        let answer = answer.into();
        self.answers.push(Answer { link: self.link.clone(), question, answer });
    }

    pub fn passed(&self) -> bool {
        self.checks.iter().all(|c| c.status != Status::Fail)
    }

    pub fn markdown(&self) -> String {
        let mut out = String::from("## Perguntas em aberto\n\n");
        if self.answers.is_empty() {
            out.push_str("Nenhuma respondida nesta rodada.\n");
        }
        for a in &self.answers {
            let _ = writeln!(out, "- **{}** ({}): {}", a.question, a.link, a.answer);
        }
        out.push_str("\n## Testes com o controle\n\n");
        out.push_str("| | Conexão | Teste | Resultado |\n|---|---|---|---|\n");
        for c in &self.checks {
            let detail = c.detail.replace('|', "\\|").replace('\n', "<br>");
            let icon = c.status.icon();
            let _ = writeln!(out, "| {icon} | {} | {} | {detail} |", c.link, c.title);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_both_formats() {
        let mut report = Report::new();
        report.check("a", "Primeiro", Status::Pass, "x | y", Value::Null);
        assert!(report.passed());
        report.set_link("cabo");
        report.check("b", "Segundo", Status::Fail, "linha\noutra", serde_json::json!({"hz": 62.5}));
        report.answer("2.4", "sim");
        assert!(!report.passed());
        let text = report.markdown();
        assert!(text.contains("| ✅ | geral | Primeiro | x \\| y |"));
        assert!(text.contains("| ❌ | cabo | Segundo | linha<br>outra |"));
        assert!(text.contains("- **2.4** (cabo): sim"));
        let json = serde_json::to_value(&report).unwrap();
        assert_eq!(json["checks"][1]["data"]["hz"], 62.5);
        assert_eq!(json["checks"][1]["status"], "fail");
        assert!(json["checks"][0].get("data").is_none());
    }
}
