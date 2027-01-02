#[tokio::main]
async fn main() {
    let h = reqwest::Client::builder().user_agent("HumbleBountyHunter/0.7.0 ( https://github.com/JeremiahJenkies/HumbleBountyHunter )").build().unwrap();
    for i in 0..6 {
        let q = if i % 2 == 0 { "recording:\"High Hopes\" AND artist:\"Panic! At The Disco\"" } else { "recording:hopes" };
        let r = h.get("https://musicbrainz.org/ws/2/recording").query(&[("query", q), ("limit", "15"), ("fmt", "json")]).send().await.unwrap();
        println!("RESULT reqwest | {q} | {} {:?}", r.status(), r.headers());
        if !r.status().is_success() { println!("{}", r.text().await.unwrap().chars().take(300).collect::<String>()); }
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    }
}
