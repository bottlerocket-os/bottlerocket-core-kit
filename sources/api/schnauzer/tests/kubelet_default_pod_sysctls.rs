use schnauzer::v2::import::{JsonSettingsResolver, StaticHelperResolver};
use serde_json::{json, Value};
use test_case::test_case;

struct Importer {
    settings_resolver: JsonSettingsResolver,
    helper_resolver: StaticHelperResolver,
}

schnauzer::impl_template_importer!(Importer, JsonSettingsResolver, StaticHelperResolver);

async fn render(version: u8, default_pod_sysctls: Option<Value>) -> String {
    let mut settings = json!({
        "settings": {
            "kubernetes": {
                "cluster-domain": "cluster.local",
                "server-tls-bootstrap": true,
                "max-pods": 29,
                "kube-reserved": {"cpu": "100m", "memory": "442Mi"},
                "allowed-unsafe-sysctls": ["net.core.somaxconn"]
            }
        }
    });
    if let Some(sysctls) = default_pod_sysctls {
        settings["settings"]["kubernetes"]["default-pod-sysctls"] = sysctls;
    }
    let importer = Importer {
        settings_resolver: JsonSettingsResolver::new(settings),
        helper_resolver: StaticHelperResolver,
    };
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!(
        "../../../packages/kubernetes-1.{version}/kubelet-config"
    ));
    schnauzer::v2::render_template_file(&importer, path)
        .await
        .unwrap()
}

fn parse(rendered: &str) -> serde_yaml::Value {
    serde_yaml::from_str(rendered).expect("rendered kubelet config is valid YAML")
}

#[tokio::test]
async fn default_pod_sysctls_rendered_on_1_38() {
    let rendered = render(
        38,
        Some(json!({
            "net.ipv4.ip_local_port_range": "1024 65000",
            "net.core.somaxconn": "4096",
            "kernel.sem": "250 32000 100 128"
        })),
    )
    .await;
    let config = parse(&rendered);
    let sysctls = config["defaultPodSysctls"]
        .as_mapping()
        .expect("defaultPodSysctls is a map");
    assert_eq!(sysctls.len(), 3);
    // Dotted keys stay single keys and values stay strings.
    assert_eq!(
        config["defaultPodSysctls"]["net.ipv4.ip_local_port_range"].as_str(),
        Some("1024 65000")
    );
    assert_eq!(
        config["defaultPodSysctls"]["net.core.somaxconn"].as_str(),
        Some("4096")
    );
    assert_eq!(
        config["defaultPodSysctls"]["kernel.sem"].as_str(),
        Some("250 32000 100 128")
    );
    // The existing allowlist is still rendered independently.
    assert_eq!(
        config["allowedUnsafeSysctls"][0].as_str(),
        Some("net.core.somaxconn")
    );
}

#[test_case(None)]
#[test_case(Some(json!({})))]
#[tokio::test]
async fn default_pod_sysctls_opt_in_on_1_38(sysctls: Option<Value>) {
    let rendered = render(38, sysctls).await;
    parse(&rendered);
    assert!(!rendered.contains("defaultPodSysctls"));
}

#[test_case(31)]
#[test_case(32)]
#[test_case(33)]
#[test_case(34)]
#[test_case(35)]
#[test_case(36)]
#[test_case(37)]
#[tokio::test]
async fn older_versions_do_not_render_default_pod_sysctls(version: u8) {
    let rendered = render(version, Some(json!({"net.core.somaxconn": "4096"}))).await;
    assert!(!rendered.contains("defaultPodSysctls"));
}

// DynamicResourceAllocation is removed upstream in 1.38, and kubelet refuses to start with an
// unrecognized feature gate.
#[tokio::test]
async fn no_removed_feature_gates_on_1_38() {
    let rendered = render(38, None).await;
    let config = parse(&rendered);
    assert!(!rendered.contains("DynamicResourceAllocation"));
    let gates = config["featureGates"]
        .as_mapping()
        .expect("featureGates is a map");
    assert_eq!(gates.len(), 1);
    assert_eq!(
        config["featureGates"]["MutableCSINodeAllocatableCount"].as_bool(),
        Some(true)
    );
}
