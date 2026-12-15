//! Render tests for the chrony-conf template.
//!
//! `settings.ntp.time-servers` can be a list of URLs or a list of server objects.
//! These tests render each form with schnauzer's real helpers.

use schnauzer::v2::import::{JsonSettingsResolver, StaticHelperResolver, TemplateImporter};
use serde_json::json;

const CHRONY_CONF: &str = include_str!("../../../../packages/chrony/chrony-conf");

struct TestImporter {
    settings_resolver: JsonSettingsResolver,
    helper_resolver: StaticHelperResolver,
}

impl TemplateImporter for TestImporter {
    type SettingsResolver = JsonSettingsResolver;
    type HelperResolver = StaticHelperResolver;

    fn settings_resolver(&self) -> &Self::SettingsResolver {
        &self.settings_resolver
    }

    fn helper_resolver(&self) -> &Self::HelperResolver {
        &self.helper_resolver
    }
}

async fn try_render(
    settings: serde_json::Value,
) -> Result<String, schnauzer::v2::error::RenderError> {
    let importer = TestImporter {
        settings_resolver: JsonSettingsResolver::new(settings),
        helper_resolver: StaticHelperResolver,
    };
    schnauzer::v2::render_template_str(&importer, CHRONY_CONF).await
}

async fn render(settings: serde_json::Value) -> String {
    try_render(settings)
        .await
        .expect("chrony-conf should render without error")
}

const TAIL: &str = "driftfile /var/lib/chrony/drift\n\
                    makestep 1.0 3\n\
                    dumponexit\n\
                    dumpdir /var/lib/chrony\n";
const END: &str = "user chrony\nrtcsync\n";

fn expected(servers: &str) -> String {
    format!("{servers}{TAIL}{END}")
}

#[tokio::test]
async fn url_list_renders_pools_with_shared_options() {
    let rendered = render(json!({"settings":{"ntp":{
        "time-servers":["169.254.169.123","2.amazon.pool.ntp.org"],
        "options":["iburst"]
    }}}))
    .await;
    assert_eq!(
        rendered,
        expected("pool 169.254.169.123 iburst\npool 2.amazon.pool.ntp.org iburst\n")
    );
}

#[tokio::test]
async fn url_list_without_shared_options_renders() {
    let rendered = render(json!({"settings":{"ntp":{"time-servers":["a.example"]}}})).await;
    assert_eq!(rendered, expected("pool a.example\n"));
}

#[tokio::test]
async fn object_list_renders_shared_then_own_options() {
    let rendered = render(json!({"settings":{"ntp":{
        "options":["iburst"],
        "time-servers":[
            {"address":"169.254.169.123","class":"server","options":["prefer","minpoll 4","maxpoll 4"]},
            {"address":"time.aws.com","class":"pool"}
        ]
    }}}))
    .await;
    assert_eq!(
        rendered,
        expected(
            "server 169.254.169.123 iburst prefer minpoll 4 maxpoll 4\npool time.aws.com iburst\n"
        )
    );
}

#[tokio::test]
async fn object_defaults_to_server_without_options() {
    let rendered = render(json!({"settings":{"ntp":{"time-servers":[
        {"address":"a.example"},
        {"address":"b.example","class":"pool","options":[]}
    ]}}}))
    .await;
    assert_eq!(rendered, expected("server a.example\npool b.example\n"));
}

#[tokio::test]
async fn server_option_follows_shared_option_with_the_same_name() {
    // chrony uses the last value of a repeated option, so the server's own
    // value must come after the shared value.
    let rendered = render(json!({"settings":{"ntp":{
        "options":["minpoll 6"],
        "time-servers":[{"address":"a.example","options":["minpoll 4"]}]
    }}}))
    .await;
    assert_eq!(rendered, expected("server a.example minpoll 6 minpoll 4\n"));
}

#[tokio::test]
async fn object_without_address_fails_to_render() {
    let result = try_render(json!({"settings":{"ntp":{"time-servers":[
        {"class":"pool"},
        {"address":"a.example"}
    ]}}}))
    .await;
    let err = result.expect_err("an object without an address should not render");
    assert!(err.to_string().contains("this.address"), "{err}");
}

#[tokio::test]
async fn empty_list_renders_no_servers() {
    let rendered = render(json!({"settings":{"ntp":{"time-servers":[]}}})).await;
    assert_eq!(rendered, expected(""));
}

#[tokio::test]
async fn configured_values_are_not_html_escaped() {
    // These deliberately synthetic values test byte preservation, not chrony
    // syntax validation. Rendering must not introduce HTML entities into config.
    let address = "example.com/?a=b&c=d";
    let option = "render-test = & < > \" ' `";
    for (servers, class) in [
        (json!([address]), "pool"),
        (json!([{"address":address,"class":"pool"}]), "pool"),
        (json!([{"address":address}]), "server"),
    ] {
        let rendered = render(json!({"settings":{"ntp":{
            "time-servers":servers,
            "options":[option]
        }}}))
        .await;
        assert_eq!(rendered, expected(&format!("{class} {address} {option}\n")));
    }
}
