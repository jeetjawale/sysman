use anyhow::Result;

#[tokio::main]
async fn main() -> Result<()> {
    sysman::run().await
}
