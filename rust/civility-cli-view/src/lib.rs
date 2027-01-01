//! A normal contract-2 terminal view. No CLI extensions are required.
use psibase_client_plugin::{
    self as pcp, envelope, host,
    term::{self, view::ApiHandler, Key, Mouse, Screen},
    Remote, Result,
};
use ratatui::{
    style::{Color, Style},
    widgets::Paragraph,
};
use std::cell::RefCell;
#[derive(Default)]
struct Panel {
    screen: Option<Screen>,
    lines: Vec<String>,
    skip: usize,
}
thread_local! {static PANEL:RefCell<Panel>=RefCell::new(Panel::default());}
fn show() {
    PANEL.with(|p| {
        let p = &mut *p.borrow_mut();
        if let Some(screen) = &mut p.screen {
            screen.draw(|f| {
                let mut body = vec![
                    "CIVILITY    /    Private dashboard".to_string(),
                    String::new(),
                ];
                body.extend(p.lines.iter().skip(p.skip).cloned());
                f.render_widget(
                    Paragraph::new(body.join("\n")).style(Style::default().fg(Color::LightCyan)),
                    f.area(),
                );
            });
            term::client().hint("R refresh   ↑ ↓ scroll   Esc close".into());
        }
    });
}
async fn refresh() {
    let result = Remote::to(host::service())
        .call_raw("summary", psio::to_pssz(&()))
        .await;
    let lines = result
        .ok()
        .and_then(|b| psio::from_pssz::<Vec<String>>(&b).ok())
        .unwrap_or_else(|| vec!["Dashboard unavailable. Press R to retry.".into()]);
    PANEL.with(|p| {
        let mut p = p.borrow_mut();
        p.lines = lines;
        p.skip = 0;
    });
    show();
}
struct View;
impl ApiHandler for View {
    async fn resize(&self, cols: u16, rows: u16) -> Result<()> {
        let first = PANEL.with(|p| {
            let mut p = p.borrow_mut();
            if let Some(s) = &mut p.screen {
                s.resize(cols, rows);
                false
            } else {
                p.screen = Some(Screen::new(cols, rows));
                true
            }
        });
        show();
        if first {
            refresh().await;
        }
        Ok(())
    }
    async fn key(&self, key: Key) -> Result<()> {
        match key.code.as_str() {
            "Esc" | "q" => {
                term::client().quit();
            }
            "r" | "R" => refresh().await,
            "Down" | "Up" => {
                PANEL.with(|p| {
                    let mut p = p.borrow_mut();
                    p.skip = if key.code == "Up" {
                        p.skip.saturating_sub(1)
                    } else {
                        (p.skip + 1).min(p.lines.len().saturating_sub(1))
                    };
                });
                show();
            }
            _ => {}
        }
        Ok(())
    }
    async fn present(&self, _route: String, _request: String) -> Result<()> {
        refresh().await;
        Ok(())
    }
    async fn mouse(&self, _mouse: Mouse) -> Result<()> {
        Ok(())
    }
}
pcp::export! {contract:6,interfaces:[],tables:[],dispatch:|m:pcp::Incoming|async move{
if m.from==envelope::HOST{term::view::api_dispatch(&View,&m.method,&m.body).await}else{Ok(Vec::new())}
},}
