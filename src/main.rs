use axum::{
    Router, routing::get,
    response::{Html, IntoResponse, Response},
    http::StatusCode,
    extract::Path,
};
use pulldown_cmark::{Options, Parser, html};
use std::collections::HashMap;
use tower_http::services::ServeDir;

// ── Page shell ───────────────────────────────────────
// Reads templates/shell.html at request time.
// Uses __TITLE__ and __BODY__ tokens to avoid format! curly-brace escaping.
async fn shell(title: &str, body: &str) -> String {
    let template = tokio::fs::read_to_string("templates/shell.html")
        .await
        .unwrap_or_else(|_| "<html><body>__BODY__</body></html>".into());
    template
        .replace("__TITLE__", title)
        .replace("__BODY__", body)
}

// ── Frontmatter parser ───────────────────────────────
fn parse_frontmatter(text: &str) -> (HashMap<String, String>, &str) {
    let mut meta = HashMap::new();
    let text = text.trim_start();

    if !text.starts_with("---") {
        return (meta, text);
    }

    let rest = &text[3..];
    let Some(close) = rest.find("\n---") else {
        return (meta, text);
    };

    for line in rest[..close].lines() {
        if let Some(i) = line.find(':') {
            let key = line[..i].trim().to_string();
            let val = line[i + 1..].trim().to_string();
            if !key.is_empty() {
                meta.insert(key, val);
            }
        }
    }

    let body = rest[close + 4..].trim_start();
    (meta, body)
}

fn render_md(md: &str) -> String {
    let mut out = String::new();
    html::push_html(&mut out, Parser::new_ext(md, Options::all()));
    out
}

// ── Server ───────────────────────────────────────────
#[tokio::main]
async fn main() {
    let app = Router::new()
        .route("/",             get(index))
        .route("/blogs",        get(blogs))
        .route("/blogs/{slug}", get(blog_post))
        .nest_service("/static", ServeDir::new("static"));

    let listener = tokio::net::TcpListener::bind("0.0.0.0:3000").await.unwrap();
    println!("Listening on http://localhost:3000");
    axum::serve(listener, app).await.unwrap();
}

// ── Handlers ─────────────────────────────────────────
async fn index() -> Response {
    match tokio::fs::read_to_string("static/index.html").await {
        Ok(html) => Html(html).into_response(),
        Err(_)   => (StatusCode::INTERNAL_SERVER_ERROR, "Page not found").into_response(),
    }
}

async fn blogs() -> Response {
    let dir = std::path::Path::new("content/blogs");
    let mut posts: Vec<(String, String, String, String)> = Vec::new(); // (date, slug, title, rendered_html)

    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("md") { continue; }

            let Ok(text) = std::fs::read_to_string(&path) else { continue };
            let (meta, md_body) = parse_frontmatter(&text);

            let slug     = path.file_stem().and_then(|s| s.to_str()).unwrap_or_default().to_string();
            let title    = meta.get("title").cloned().unwrap_or_else(|| slug.clone());
            let date     = meta.get("date").cloned().unwrap_or_default();
            let rendered = render_md(md_body);

            posts.push((date, slug, title, rendered));
        }
    }

    posts.sort_by(|a, b| b.0.cmp(&a.0));

    let mut feed = String::new();
    for (date, _slug, title, rendered) in &posts {
        feed.push_str(&format!(
            "<article class=\"blog-post-full\">\
               <div class=\"blog-post-header\">\
                 <h1 class=\"blog-post-title\">{title}</h1>\
                 <p class=\"blog-post-date\">// {date}</p>\
               </div>\
               <div class=\"prose\">{rendered}</div>\
             </article>"
        ));
    }

    if feed.is_empty() {
        feed = "<p class=\"about-text\">no posts yet — add a <code>.md</code> file to <code>content/blogs/</code>.</p>".into();
    }

    let body = format!(
        "<section class=\"section\">\
           <h2 class=\"section-title reveal\">blog</h2>\
           <div class=\"blog-feed\">{feed}</div>\
         </section>"
    );

    Html(shell("Blog", &body).await).into_response()
}

async fn blog_post(Path(slug): Path<String>) -> Response {
    if slug.chars().any(|c| !c.is_alphanumeric() && c != '-' && c != '_') {
        return (StatusCode::NOT_FOUND, "Not found").into_response();
    }

    let path = format!("content/blogs/{slug}.md");
    let text = match tokio::fs::read_to_string(&path).await {
        Ok(t)  => t,
        Err(_) => return (StatusCode::NOT_FOUND, "Post not found").into_response(),
    };

    let (meta, md_body) = parse_frontmatter(&text);
    let title    = meta.get("title").cloned().unwrap_or_else(|| slug.clone());
    let date     = meta.get("date").cloned().unwrap_or_default();
    let rendered = render_md(md_body);

    let body = format!(
        "<section class=\"section\">\
           <a href=\"/blogs\" class=\"blog-back\">← all posts</a>\
           <div class=\"blog-post-header\">\
             <h1 class=\"blog-post-title\">{title}</h1>\
             <p class=\"blog-post-date\">// {date}</p>\
           </div>\
           <div class=\"prose\">{rendered}</div>\
         </section>"
    );

    Html(shell(&title, &body).await).into_response()
}
