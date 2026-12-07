use schnauzer::v2::import::{JsonSettingsResolver, StaticHelperResolver};
use serde_json::{json, Value};
use test_case::test_case;

struct Importer {
    settings_resolver: JsonSettingsResolver,
    helper_resolver: StaticHelperResolver,
}
schnauzer::impl_template_importer!(Importer, JsonSettingsResolver, StaticHelperResolver);

async fn render(
    component: &str,
    kubelet: Value,
    containerd: Value,
) -> Result<String, Box<dyn std::error::Error>> {
    let importer = Importer {
        settings_resolver: JsonSettingsResolver::new(json!({
            "settings": {
                "kubernetes": {"kubelet-protected-memory": kubelet},
                "container-runtime": {"protected-memory": containerd},
            }
        })),
        helper_resolver: StaticHelperResolver,
    };
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!(
        "../../../packages/release/{component}-protected-memory-conf"
    ));
    Ok(schnauzer::v2::render_template_file(&importer, path).await?)
}

#[test_case(Value::Null, Value::Null, [0, 0, 0]; "unset")]
#[test_case(json!("128Mi"), json!("128Mi"), [134217728, 134217728, 268435456]; "equal")]
#[test_case(json!("200Mi"), json!("300Mi"), [209715200, 314572800, 524288000]; "different")]
#[test_case(Value::Null, json!("128Mi"), [0, 134217728, 134217728]; "kubelet unset")]
#[test_case(json!("0"), json!("0"), [0, 0, 0]; "both zero")]
#[test_case(json!("1"), json!("1"), [1, 1, 2]; "bare bytes")]
#[test_case(json!("1Ti"), json!("0"), [1 << 40, 0, 1 << 40]; "tebibytes")]
#[test_case(
    json!("18446744073709551614"), json!("1"),
    [u64::MAX - 1, 1, u64::MAX - 1];
    "capped parent"
)]
#[tokio::test]
async fn templates_render_bytes(kubelet: Value, containerd: Value, expected: [u64; 3]) {
    for ((component, section), bytes) in [
        ("kubelet", "Service"),
        ("containerd", "Service"),
        ("runtime", "Slice"),
    ]
    .into_iter()
    .zip(expected)
    {
        let output = render(component, kubelet.clone(), containerd.clone())
            .await
            .unwrap();
        assert_eq!(output.trim(), format!("[{section}]\nMemoryMin={bytes}"));
    }
}

#[test_case(json!("-1Mi"); "negative")]
#[test_case(json!("1.5Gi"); "fraction")]
#[test_case(json!("01Mi"); "leading zero")]
#[test_case(json!("1G"); "SI suffix")]
#[test_case(json!(123); "number")]
#[test_case(json!("1Mi\nMemoryMin=0"); "newline injection")]
#[test_case(json!("18446744073709551615"); "u64 max")]
#[tokio::test]
async fn templates_reject_invalid_values(value: Value) {
    assert!(render("runtime", value.clone(), Value::Null).await.is_err());
    assert!(render("runtime", Value::Null, value).await.is_err());
}
