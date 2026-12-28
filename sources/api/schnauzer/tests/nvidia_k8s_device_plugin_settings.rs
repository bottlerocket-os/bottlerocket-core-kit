use schnauzer::v2::import::{JsonSettingsResolver, StaticHelperResolver};
use serde_json::{json, Value};
use test_case::{test_case, test_matrix};

struct Importer {
    settings_resolver: JsonSettingsResolver,
    helper_resolver: StaticHelperResolver,
}

schnauzer::impl_template_importer!(Importer, JsonSettingsResolver, StaticHelperResolver);

const DEFAULT: &str = "nvidia-k8s-device-plugin-exec-start-conf";
const COMPAT: &str = "nvidia-k8s-device-plugin-exec-start-conf-compat";
const DISABLE_HEALTHCHECKS_ENV_PREFIX: &str = "Environment=DP_DISABLE_HEALTHCHECKS=";
const CONF: &str = "nvidia-k8s-device-plugin-conf.in";

async fn render(template: &str, nvidia: Option<Value>) -> String {
    let mut settings = json!({"settings": {"kubelet-device-plugins": {}}});
    if let Some(nvidia) = nvidia {
        settings["settings"]["kubelet-device-plugins"]["nvidia"] = nvidia;
    }
    let importer = Importer {
        settings_resolver: JsonSettingsResolver::new(settings),
        helper_resolver: StaticHelperResolver,
    };
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../packages/nvidia-k8s-device-plugin")
        .join(template);
    schnauzer::v2::render_template_file(&importer, path)
        .await
        .unwrap()
}

fn health_check_lines(rendered: &str) -> Vec<&str> {
    rendered
        .lines()
        .filter(|line| line.starts_with(DISABLE_HEALTHCHECKS_ENV_PREFIX))
        .collect()
}

#[test_matrix(
    [DEFAULT, COMPAT],
    [("[94]", "94"), ("[94,119]", "94,119"), ("[13,94,119]", "13,94,119"), (r#""all""#, "all")],
    [None, Some(true)]
)]
#[tokio::test]
async fn renders_disable_health_checks_when_set(
    template: &str,
    case: (&str, &str),
    enabled: Option<bool>,
) {
    let (stored, rendered_value) = case;
    let mut nvidia =
        json!({"disable-health-checks": serde_json::from_str::<Value>(stored).unwrap()});
    if let Some(enabled) = enabled {
        nvidia["enabled"] = json!(enabled);
    }
    let rendered = render(template, Some(nvidia)).await;

    let expected = format!("{DISABLE_HEALTHCHECKS_ENV_PREFIX}{rendered_value}");
    assert_eq!(health_check_lines(&rendered), vec![expected.as_str()]);

    // systemd only applies Environment= inside the [Service] section.
    let service = rendered.find("[Service]").unwrap();
    let env = rendered.find(&expected).unwrap();
    assert!(service < env);
}

#[test_matrix([DEFAULT, COMPAT], [None, Some(true)])]
#[tokio::test]
async fn omits_disable_health_checks_when_unset(template: &str, enabled: Option<bool>) {
    let nvidia = match enabled {
        Some(enabled) => json!({"enabled": enabled, "pass-device-specs": true}),
        None => json!({"pass-device-specs": true}),
    };
    let rendered = render(template, Some(nvidia)).await;

    assert!(rendered.contains("ExecStart=/usr/bin/nvidia-device-plugin"));
    assert!(!rendered.contains("DP_DISABLE_HEALTHCHECKS"));
}

#[test_matrix([DEFAULT, COMPAT], [json!([]), json!("")])]
#[tokio::test]
async fn empty_disable_health_checks_renders_same_as_unset(template: &str, empty: Value) {
    let unset = render(template, Some(json!({"pass-device-specs": true}))).await;
    let reset = render(
        template,
        Some(json!({"pass-device-specs": true, "disable-health-checks": empty})),
    )
    .await;
    assert_eq!(reset, unset);
    assert!(health_check_lines(&reset).is_empty());
}

#[test_matrix([DEFAULT, COMPAT], [json!([94]), json!("all")])]
#[tokio::test]
async fn omits_disable_health_checks_when_plugin_disabled(template: &str, value: Value) {
    let rendered = render(
        template,
        Some(json!({"enabled": false, "disable-health-checks": value})),
    )
    .await;

    assert!(rendered.contains("ExecStart=/usr/bin/true"));
    assert!(!rendered.contains("DP_DISABLE_HEALTHCHECKS"));
}

#[test_matrix([DEFAULT, COMPAT])]
#[tokio::test]
async fn renders_nothing_without_nvidia_settings(template: &str) {
    let rendered = render(template, None).await;
    assert!(rendered.trim().is_empty());
}

#[test_case(Some(json!({"gdrcopy-enabled": true})), true; "enabled")]
#[test_case(Some(json!({"gdrcopy-enabled": false})), false; "disabled")]
#[test_case(Some(json!({"pass-device-specs": true})), false; "unset")]
#[test_case(None, false; "no nvidia settings")]
#[tokio::test]
async fn renders_gdrcopy_enabled_flag(nvidia: Option<Value>, expected: bool) {
    let rendered = render(CONF, nvidia).await;
    let config: serde_yaml::Value = serde_yaml::from_str(&rendered).unwrap();
    assert_eq!(config["flags"]["gdrcopyEnabled"].as_bool(), Some(expected));
}
