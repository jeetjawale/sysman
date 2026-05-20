use super::CommandProvider;

pub async fn collect_logged_in_users(provider: &dyn CommandProvider) -> Vec<String> {
    if !command_exists(provider, "who").await {
        return Vec::new();
    }
    let Ok(output) = provider.run("who", &[]).await else {
        return Vec::new();
    };
    if !output.success {
        return Vec::new();
    }
    output
        .stdout
        .lines()
        .take(6)
        .map(|line| line.trim().to_string())
        .collect()
}

pub async fn collect_login_history(provider: &dyn CommandProvider) -> Vec<String> {
    if !command_exists(provider, "last").await {
        return Vec::new();
    }
    let Ok(output) = provider.run("last", &["-n", "6"]).await else {
        return Vec::new();
    };
    if !output.success {
        return Vec::new();
    }
    output
        .stdout
        .lines()
        .filter(|line| !line.trim().is_empty() && !line.contains("wtmp begins"))
        .take(6)
        .map(|line| line.trim().to_string())
        .collect()
}

pub async fn collect_ssh_sessions(provider: &dyn CommandProvider) -> Vec<String> {
    let mut rows = Vec::new();
    if command_exists(provider, "ss").await
        && let Ok(output) = provider.run("ss", &["-tnp"]).await
        && output.success
    {
        rows.extend(
            output
                .stdout
                .lines()
                .filter(|line| line.contains("ESTAB") && line.contains(":22"))
                .take(6)
                .map(|line| line.trim().to_string()),
        );
    }

    if rows.is_empty()
        && command_exists(provider, "who").await
        && let Ok(output) = provider.run("who", &[]).await
        && output.success
    {
        rows.extend(
            output
                .stdout
                .lines()
                .filter(|line| line.contains("pts/") && line.contains('('))
                .take(6)
                .map(|line| line.trim().to_string()),
        );
    }

    rows
}

async fn command_exists(provider: &dyn CommandProvider, binary: &str) -> bool {
    provider
        .run("which", &[binary])
        .await
        .is_ok_and(|output| output.success)
}
