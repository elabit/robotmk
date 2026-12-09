pub mod helper;
pub mod otlp_receiver;
use crate::helper::{directory_entries, run_scheduler, var};
use crate::otlp_receiver::FakeOtlpReceiver;
use anyhow::Result as AnyhowResult;
use camino::{Utf8Path, Utf8PathBuf};
use robotmk::config::{
    CondaConfig, Config, EnvironmentConfig, ExecutionConfig, OtlpExportConfig, OtlpExportProtocol,
    PlanConfig, PlanMetadata, RCCConfig, RCCProfileConfig, RetryStrategy, RobotConfig,
    SequentialPlanGroup, SessionConfig, Source, WorkingDirectoryCleanupConfig,
};
use robotmk::machine_id::machine_id;
use robotmk::section::Host;
use std::fs::read_to_string;

// Test that a robot run by the scheduler exports its traces and logs through the listener of the
// Robotmk library. Requires the library in the system Python.
#[tokio::test]
#[ignore]
async fn test_scheduler_exports_robot_run_via_otlp() -> AnyhowResult<()> {
    let receiver = FakeOtlpReceiver::start().await?;
    let test_dir = tempfile::tempdir()?;
    let test_dir_path = Utf8PathBuf::try_from(test_dir.path().to_path_buf())?;
    let config = create_config(
        &test_dir_path,
        &Utf8PathBuf::from(var("CARGO_MANIFEST_DIR")?)
            .join("tests")
            .join("minimal_suite"),
        receiver.port(),
    );

    run_scheduler(
        &test_dir_path,
        &config,
        var("N_SECONDS_RUN_MAX")?.parse::<u64>()?,
    )
    .await?;

    let plan_working_directory = test_dir_path
        .join("working")
        .join("plans")
        .join("otlp_export");
    let plan_run_ids = directory_entries(&plan_working_directory, 1);
    assert_eq!(plan_run_ids.len(), 1);
    // Robot succeeds even if the listener cannot be loaded or cannot export, and reports it here.
    eprintln!(
        "stderr of robot:\n{}",
        read_to_string(
            plan_working_directory
                .join(&plan_run_ids[0])
                .join("1.stderr")
        )?
    );
    let mut expected_cmk_attributes = vec![
        ("cmk.application".to_string(), "app".to_string()),
        ("cmk.attempt".to_string(), "1".to_string()),
        ("cmk.plan_run_id".to_string(), plan_run_ids[0].clone()),
        ("cmk.suite".to_string(), "minimal_suite".to_string()),
        ("cmk.variant".to_string(), "variant".to_string()),
    ];
    if let Some(machine_id) = machine_id() {
        expected_cmk_attributes.insert(2, ("cmk.machine_id".to_string(), machine_id));
    }

    assert_eq!(receiver.span_names("suite"), ["Tasks"]);
    assert_eq!(
        receiver.span_names("test"),
        ["Addition One", "Addition Two", "Addition Three"]
    );
    assert_eq!(
        receiver.trace_resource_attributes("cmk."),
        [expected_cmk_attributes.clone()]
    );
    assert_eq!(
        receiver.log_resource_attributes("cmk."),
        [expected_cmk_attributes]
    );
    assert!(
        receiver
            .log_bodies()
            .contains(&"${result} = 25".to_string())
    );

    Ok(())
}

fn create_config(runtime_dir: &Utf8Path, suite_dir: &Utf8Path, otlp_port: u16) -> Config {
    Config {
        runtime_directory: runtime_dir.into(),
        rcc_config: RCCConfig {
            binary_path: "".into(),
            profile_config: RCCProfileConfig::Default,
            robocorp_home_base: runtime_dir.join("rc_home_base"),
        },
        conda_config: CondaConfig {
            micromamba_binary_path: "".into(),
            base_directory: runtime_dir.join("conda_base"),
        },
        otlp_export: Some(OtlpExportConfig {
            protocol: OtlpExportProtocol::Http,
            host: "127.0.0.1".into(),
            port: otlp_port,
            tls: None,
            basic_auth: None,
        }),
        plan_groups: vec![SequentialPlanGroup {
            plans: vec![PlanConfig {
                id: "otlp_export".into(),
                source: Source::Manual {
                    base_dir: suite_dir.into(),
                },
                robot_config: RobotConfig {
                    robot_target: "tasks.robot".into(),
                    top_level_suite_name: None,
                    suites: vec![],
                    tests: vec![],
                    test_tags_include: vec![],
                    test_tags_exclude: vec![],
                    variables: vec![],
                    variable_files: vec![],
                    argument_files: vec![],
                    exit_on_failure: false,
                    environment_variables_rendered_obfuscated: vec![],
                },
                execution_config: ExecutionConfig {
                    n_attempts_max: 1,
                    retry_strategy: RetryStrategy::Complete,
                    timeout: 30,
                },
                environment_config: EnvironmentConfig::System,
                session_config: SessionConfig::Current,
                working_directory_cleanup_config: WorkingDirectoryCleanupConfig::MaxExecutions(4),
                host: Host::Source,
                metadata: PlanMetadata {
                    application: "app".into(),
                    suite_name: "minimal_suite".into(),
                    variant: "variant".into(),
                },
            }],
            execution_interval: 30,
        }],
    }
}
