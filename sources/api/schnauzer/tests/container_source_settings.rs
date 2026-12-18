//! Container `source` settings must render into the host and bootstrap container configs as the
//! same string that is stored in the API, whatever characters it contains.

use schnauzer::v2::import::{JsonSettingsResolver, StaticHelperResolver};
use serde_json::json;
use test_case::test_matrix;

struct Importer {
    settings_resolver: JsonSettingsResolver,
    helper_resolver: StaticHelperResolver,
}

schnauzer::impl_template_importer!(Importer, JsonSettingsResolver, StaticHelperResolver);

#[derive(Debug, Clone, Copy)]
enum Template {
    HostContainers,
    BootstrapContainers,
}

/// Render the template from `packages/os` for one container named `agent` and return the
/// settings parsed back from the rendered config, keyed by setting name.
async fn render_agent(template: Template, source: &str) -> toml::Table {
    let (file, table, container) = match template {
        Template::HostContainers => (
            "host-containers-toml",
            "host-containers",
            json!({"source": source, "enabled": true}),
        ),
        Template::BootstrapContainers => (
            "bootstrap-containers-toml",
            "bootstrap-containers",
            json!({"source": source, "mode": "always"}),
        ),
    };
    let importer = Importer {
        settings_resolver: JsonSettingsResolver::new(
            json!({"settings": {table: {"agent": container}}}),
        ),
        helper_resolver: StaticHelperResolver,
    };
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../packages/os")
        .join(file);
    let rendered = schnauzer::v2::render_template_file(&importer, path)
        .await
        .unwrap();
    let mut config: toml::Table =
        toml::from_str(&rendered).unwrap_or_else(|e| panic!("{rendered}\n{e}"));
    let containers = match template {
        Template::HostContainers => config.remove("host-containers").unwrap(),
        Template::BootstrapContainers => toml::Value::Table(config),
    };
    let toml::Value::Table(mut containers) = containers else {
        panic!("not a table: {rendered}");
    };
    assert_eq!(containers.len(), 1, "{rendered}");
    let toml::Value::Table(agent) = containers.remove("agent").unwrap() else {
        panic!("not a table: {rendered}");
    };
    agent
}

#[test_matrix(
    [Template::HostContainers, Template::BootstrapContainers],
    [
        "public.ecr.aws/bottlerocket/bottlerocket-admin:v0.21.6",
        "111122223333.dkr.ecr.us-west-2.amazonaws.com/agent@sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
        r#"registry.example.com/double"quote"#,
        "registry.example.com/single'quote",
        r#"registry.example.com/both"and'quotes"#,
        "registry.example.com/hash #comment",
        r"registry.example.com/back\slash",
        r"registry.example.com/escape\u0041",
        r"registry.example.com/trailing\",
    ]
)]
#[tokio::test]
async fn source_round_trips(template: Template, source: &str) {
    let agent = render_agent(template, source).await;
    assert_eq!(agent["source"].as_str(), Some(source));
    match template {
        Template::HostContainers => assert_eq!(agent["enabled"].as_bool(), Some(true)),
        Template::BootstrapContainers => assert_eq!(agent["mode"].as_str(), Some("always")),
    }
    assert_eq!(agent.len(), 2);
}
