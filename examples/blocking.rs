use f_judge::{Request, blocking::Client};

fn main() -> f_judge::Result<()> {
    let client = Client::from_env()?;
    let request = Request::ask("Is this about billing?", "I was charged twice.");
    let response = client.execute(request)?;
    println!("P(yes) = {}", response.answer("result")?.probability()?);
    Ok(())
}
