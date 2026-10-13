//! Removes the registry from container image sources before they are measured into PCR 8.
//!
//! `<registry>/repo[:tag][@digest]` is measured as `repo[:tag][@digest]` for every
//! `settings.host-containers.*.source` and `settings.bootstrap-containers.*.source`.

use zeroize::Zeroize;

/// The settings tables whose members carry a container image `source`.
const IMAGE_SOURCE_TABLES: &[&str] = &["host-containers", "bootstrap-containers"];

/// Remove the registry component from a container image source, if it has one.
///
/// The first path component is a registry when it contains a `.` or a `:` or is `localhost` (the
/// Docker/containerd rule), and it is a hostname with an optional numeric port. Nothing else is
/// normalized; sources without a registry yield `None` and are measured unchanged.
pub fn without_registry(source: &str) -> Option<&str> {
    let (first, rest) = source.split_once('/')?;
    is_registry(first).then_some(rest)
}

/// Whether `component` is `host[:port]`, where `host` is one or more dot-separated labels of ASCII
/// letters, digits and `-` that do not start or end with `-`, and `port` is ASCII digits.
fn is_registry(component: &str) -> bool {
    let (host, port) = match component.split_once(':') {
        Some((host, port)) => (host, Some(port)),
        None => (component, None),
    };
    let valid_port = port.is_none_or(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()));
    let valid_host = host.split('.').all(|label| {
        !label.is_empty()
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    });
    valid_port && valid_host && (host.contains('.') || port.is_some() || host == "localhost")
}

/// Rewrite every container image `source` under `settings.host-containers` and
/// `settings.bootstrap-containers` without its registry, in place.
pub fn strip_registries(settings: &mut serde_json::Value) {
    for table in IMAGE_SOURCE_TABLES {
        let Some(containers) = settings
            .pointer_mut(&format!("/settings/{table}"))
            .and_then(serde_json::Value::as_object_mut)
        else {
            continue;
        };
        for container in containers.values_mut() {
            let Some(serde_json::Value::String(source)) = container.get_mut("source") else {
                continue;
            };
            let Some(stripped) = without_registry(source).map(str::to_string) else {
                continue;
            };
            // Zeroize the registry-qualified string before replacing it.
            source.zeroize();
            *source = stripped;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use test_case::test_case;

    const DIGEST: &str = "sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    /// Settings with registry-qualified, registry-less, and missing container image sources.
    fn sample() -> serde_json::Value {
        toml::from_str(include_str!("../test_data/settings.toml")).unwrap()
    }

    #[test_case("328549459982.dkr.ecr.us-west-2.amazonaws.com/bottlerocket-admin:v0.21.6", "bottlerocket-admin:v0.21.6"; "ecr")]
    #[test_case("328549459982.dkr.ecr-fips.us-gov-west-1.amazonaws.com/bottlerocket-admin:v0.21.6", "bottlerocket-admin:v0.21.6"; "ecr fips")]
    #[test_case("111122223333.dkr.ecr.cn-north-1.amazonaws.com.cn/team/agent:v1", "team/agent:v1"; "ecr china")]
    #[test_case("public.ecr.aws/bottlerocket/bottlerocket-control:v0.21.6", "bottlerocket/bottlerocket-control:v0.21.6"; "ecr public")]
    #[test_case("docker.io/library/nginx:latest", "library/nginx:latest"; "docker hub")]
    #[test_case("quay.io/prometheus/node-exporter:v1.5.0", "prometheus/node-exporter:v1.5.0"; "quay")]
    #[test_case("localhost/repo:tag", "repo:tag"; "localhost")]
    #[test_case("localhost:5000/repo:tag", "repo:tag"; "localhost with port")]
    #[test_case("registry.example.com:443/a/b/c@", "a/b/c@"; "registry with port")]
    #[test_case("111122223333.dkr.ecr.us-east-1.amazonaws.com/agent@sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef", "agent@sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"; "keeps digest")]
    #[test_case("111122223333.dkr.ecr.us-east-1.amazonaws.com/team/agent:v1@sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef", "team/agent:v1@sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"; "keeps tag and digest")]
    #[test_case("111122223333.dkr.ecr.us-east-1.amazonaws.com/agent", "agent"; "keeps bare repository")]
    fn strips_the_registry(input: &str, expected: &str) {
        assert_eq!(without_registry(input), Some(expected));
    }

    #[test_case("nginx:latest"; "image and tag")]
    #[test_case("library/nginx:latest"; "namespaced image")]
    #[test_case("bottlerocket-admin:v0.21.6"; "bottlerocket image")]
    #[test_case("agent@sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"; "digest")]
    #[test_case("team/agent:v1"; "namespaced tag")]
    #[test_case(""; "empty")]
    #[test_case("[::1]:5000/repo:tag"; "ipv6 registry")]
    #[test_case("registry.example.com:/repo:tag"; "empty port")]
    #[test_case("registry.example.com:https/repo:tag"; "non-numeric port")]
    #[test_case("registry.example.com:443:443/repo:tag"; "two ports")]
    #[test_case("registry..example.com/repo:tag"; "empty label")]
    #[test_case("registry.example.com./repo:tag"; "trailing dot")]
    #[test_case("-registry.example.com/repo:tag"; "label starts with hyphen")]
    #[test_case("registry-.example.com/repo:tag"; "label ends with hyphen")]
    #[test_case("my_registry.example.com/repo:tag"; "underscore")]
    #[test_case("registry.example.com#/repo:tag"; "hash")]
    #[test_case("registry.example.com?/repo:tag"; "question mark")]
    #[test_case("registry.example.com repo/repo:tag"; "space")]
    #[test_case(r#"registry.example.com\u002Frepo:tag" #/repo:tag"#; "backslash and quote")]
    fn leaves_sources_without_a_registry_untouched(input: &str) {
        assert_eq!(without_registry(input), None);
    }

    #[test_case("111111111111.dkr.ecr.us-east-1.amazonaws.com"; "ecr us-east-1")]
    #[test_case("222222222222.dkr.ecr.eu-west-1.amazonaws.com"; "ecr eu-west-1 other account")]
    #[test_case("public.ecr.aws"; "ecr public")]
    fn different_registries_collapse_to_the_same_value(registry: &str) {
        let source = format!("{registry}/agent@{DIGEST}");
        assert_eq!(
            without_registry(&source),
            Some(format!("agent@{DIGEST}").as_str())
        );
    }

    #[test]
    fn strips_registries_in_both_container_tables_only() {
        let mut v = sample();
        strip_registries(&mut v);
        for (pointer, expected) in [
            (
                "/settings/host-containers/admin/source",
                "bottlerocket-admin:v0.21.6",
            ),
            (
                "/settings/host-containers/control/source",
                "bottlerocket/bottlerocket-control:v0.21.6",
            ),
            ("/settings/host-containers/plain/source", "nginx:latest"),
            (
                "/settings/bootstrap-containers/agent/source",
                &format!("agent@{DIGEST}"),
            ),
            (
                "/settings/motd",
                "328549459982.dkr.ecr.us-west-2.amazonaws.com/not-a-source",
            ),
            ("/settings/aws/region", "us-west-2"),
        ] {
            assert_eq!(v.pointer(pointer).unwrap(), expected, "{pointer}");
        }
    }

    #[test_case(json!({"settings": {"aws": {"region": "us-west-2"}}}); "no container tables")]
    #[test_case(json!({}); "empty")]
    #[test_case(json!({"settings": {"host-containers": {"weird": {"source": 42}, "flat": "x.io/y"}, "bootstrap-containers": "not-a-table"}}); "non-string sources and non-table shapes")]
    fn strip_is_a_no_op(original: serde_json::Value) {
        let mut v = original.clone();
        strip_registries(&mut v);
        assert_eq!(v, original);
    }
}
