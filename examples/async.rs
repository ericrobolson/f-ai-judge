use f_judge::{Client, Question, Request};

#[tokio::main(flavor = "current_thread")]
async fn main() -> f_judge::Result<()> {
    let client = Client::from_env()?;
    let request = Request::new("Save crashes every time.")
        .question("bug", Question::ask("Is this a bug?"))
        .question(
            "team",
            Question::choose("Route to a team", ["engineering", "sales"])?,
        )
        .question("impact", Question::score("Impact?", ["Minor", "Blocking"])?);
    let response = client.execute(request).await?;
    println!("P(bug) = {}", response.answer("bug")?.probability()?);
    println!("Team = {}", response.answer("team")?.choice()?);
    println!("Impact = {}", response.answer("impact")?.score()?);
    Ok(())
}
