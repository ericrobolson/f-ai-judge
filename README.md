# f-judge

Rust library and CLI for [Jev System One](https://docs.typesafe.ai/api/system-one).
Inference runs remotely. Only send state and images you intend to share with
the configured service. Live inference can incur charges.

Set `TYPESAFE_API_KEY` through your shell or secret manager. Both clients and
the CLI accept `JEV_API_KEY` as a fallback.

## Use from Rust

Add one of the following dependencies to your project's `Cargo.toml`. The package
is named `f-judge` and the Rust import is `f_judge`. Git dependencies need a
revision containing the library. Once you have a working revision, pin it
with `rev` in place of `branch`. For local development, replace `git` and
`branch` with `path = "../f-ai-judge"`.

### Blocking

```toml
[dependencies]
f-judge = { git = "https://github.com/ericrobolson/f-ai-judge", branch = "main", default-features = false, features = ["sync"] }
```

```rust
use f_judge::{Request, blocking::Client};

fn main() -> f_judge::Result<()> {
    let client = Client::from_env()?;
    let request = Request::ask("Is this about billing?", "I was charged twice.");
    let response = client.execute(request)?;
    println!("P(yes) = {}", response.answer("result")?.probability()?);
    Ok(())
}
```

### Async

Use the async client inside a Tokio runtime. Create and use the blocking
client outside async contexts.

```toml
[dependencies]
f-judge = { git = "https://github.com/ericrobolson/f-ai-judge", branch = "main", default-features = false, features = ["async"] }
tokio = { version = "1", features = ["rt", "macros"] }
```

This example sends three named questions in one request.

```rust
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
```

Enable `features = ["async", "sync"]` to use both clients. The default `cli`
feature enables `sync` and the command-line dependencies. With all features
disabled, request builders remain available without an HTTP client.

### Other operations

Reuse a client across calls. Clones share its HTTP connection pool. Both
clients support the same operations. Add `.await` to async network calls.

- `client.models()?` returns the native model listing.
- `client.execute_json(body)?` accepts and returns `serde_json::Value`. Add
  `serde_json = "1"` to your project to construct JSON with `serde_json::json!`.
- `Request::from_json(body)?.part("photo", "photo.jpg")?` binds a file to
  a named multipart field. See [box.json](examples/box.json).
- `Request::new("").question("target", Question::bounding_box("Find Save")).images(["screen.png"])?`
  builds an image request. Read the result with `response.answer("target")?.bounding_box()?`.
- `response.into_json()` preserves the full response, including usage and extra
  provider fields. Typed accessors check the requested question name and type.

For explicit configuration, pass
`Config::new(api_key).timeout(std::time::Duration::from_secs(30)).model("jev-latest").long_context(true)`
to `Client::new`. Import `f_judge::Config`. This bypasses environment settings.
A request's `.model(...)` takes precedence over the client default.
Match `f_judge::Error::Api { status, .. }` for HTTP errors or
`f_judge::Error::Timeout` for timeouts. Requests are never automatically retried.

Run the examples from this checkout with a configured key.

```bash
cargo run --no-default-features --features sync --example blocking
cargo run --no-default-features --features async --example async
```

## CLI setup

Use a recent stable Rust toolchain (edition 2024). Run `make install` to build
and install the release binary in `~/bin`. Include that directory in your PATH.
To install directly from GitHub once the crate is on main, run
`cargo install --git https://github.com/ericrobolson/f-ai-judge --locked f-judge`.

These optional live checks contact the service. Inference may incur charges.

```bash
f-judge models --pretty
printf 'I was charged twice.' | f-judge ask 'Is this about billing?' --plain
```

## Native JSON

Pass a [System One request](https://docs.typesafe.ai/api/system-one) containing
`state` and a map of named `questions`. You can mix question types, nest JSON
within instructions and criteria, and supply your own assets. The native response
includes named answers, model, usage, and any additional provider fields.

```bash
f-judge < examples/mixed.json
f-judge run examples/mixed.json --pretty
f-judge --file examples/mixed.json | jq '.answers.severity.score'
git diff | f-judge --questions examples/questions.json
```

The last form takes a question map alone and uses stdin as state. Use
`--json-state` for structured input. Explicit `--state TEXT` or
`--state-file PATH` selects the state source instead of reading stdin.
These flags also work with shortcuts.

## Shortcuts

Each builds a request with a single question named `result`.

```bash
git diff | f-judge ask 'Is this a breaking change?'
f-judge choose 'Classify the report' bug feature docs --state 'Save crashes'
f-judge choose 'Route this' --option 'sales=New order' --option 'support=Existing order' --state 'Where is my order?'
f-judge score 'Urgency?' --level 'Can wait' --level 'Today' --level 'Immediately' --state 'Site down'
f-judge box 'Find the save button' --image screenshot.png
f-judge ask 'Are these the same object?' --image a.jpg --image b.jpg
f-judge run examples/box.json --part photo=photo.jpg
```

Use `--image` for PNG or JPEG files. A single image alone becomes the state
reference. Multiple images or accompanying text produce an object with
`content` and `images`. Native requests support inline base64 assets or one
`--part NAME=PATH` per named multipart field. Image requests and Box questions
enable TypeSafe's experimental images header automatically. Use `--long-context`
to opt into the experimental long-context header. Consult the
[image rules](https://docs.typesafe.ai/images) for model support and limits.

## Scripts

With one question, `--plain` prints the Noul probability of yes, the Choice
label, the fractional Score (levels start at zero), or a JSON object of normalized
Box edges. Use `--threshold 0.9` to suppress output below 90% confidence.
Noul confidence is the larger of p and 1 − p. Other types use Jev's confidence.

`check` is silent and treats a probability of at least 0.5 as yes.

```bash
status=0
git diff | f-judge check 'Does this require tests?' --threshold 0.9 || status=$?
case "$status" in
  0) echo 'Tests required' ;;
  1) echo 'No tests required' ;;
  2) echo 'Needs review' ;;
  *) echo 'Execution failed' >&2; exit 3 ;;
esac
```

Successful requests return 0. Only a negative check returns 1. Insufficient
confidence returns 2 and errors return 3. Diagnostics go to stderr. HTTP
errors include status and available validation codes, omitting raw error bodies
which may echo private inputs. Check credentials on 401, request shape on 422,
and quota on 429. No automatic application retries. Use `--verbose` for elapsed
time, model and token counts.

## Configuration and development

- Model precedence is `--model`, request model, `F_JUDGE_MODEL`, then `jev-latest`.
- `--timeout` overrides `F_JUDGE_TIMEOUT` in seconds (default 60).
- `F_JUDGE_BASE_URL` defaults to `https://api.typesafe.ai`. The US region uses
  `https://api.us.typesafe.ai`. Omit `/v1`. Only use trusted endpoints as
  they receive the bearer token. HTTP is allowed on loopback for testing.
- `make build` creates a debug binary. `make build-release` creates an optimized binary.
- `make run ARGS='--help'` runs from source.
- `make test-once` runs offline CLI and client tests using a loopback mock. `make test`
  watches for changes with cargo-watch. `make clean` removes build artifacts.
