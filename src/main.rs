use orchestrator::{bootstrap, error::Result};

#[tokio::main]
async fn main() -> Result<()> {
    bootstrap::run().await
}
