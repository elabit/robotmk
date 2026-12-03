use assert_cmd::cargo::cargo_bin_cmd;
use camino::{Utf8Path, Utf8PathBuf};
use robotmk::config::{
    CondaConfig, Config, EnvironmentConfig, ExecutionConfig, OtlpExportBasicAuth, OtlpExportConfig,
    OtlpExportProtocol, PlanConfig, PlanMetadata, RCCConfig, RCCProfileConfig, RetryStrategy,
    RobotConfig, RobotFrameworkObfuscatedEnvVar, SequentialPlanGroup, SessionConfig, Source,
    WorkingDirectoryCleanupConfig,
};
use robotmk::lock::Locker;
use robotmk::results::{ConfigSection, results_directory};
use robotmk::section::{Host, WritePiggybackSection, WriteSection};
use serde::Serialize;
use std::fs::{create_dir, write};
use std::io;
use std::process::Output;
use tempfile::tempdir;

#[test]
#[ignore]
fn test_agent_plugin() -> anyhow::Result<()> {
    let temp_dir = tempdir()?;
    let temp_dir_path = Utf8PathBuf::try_from(temp_dir.path().to_path_buf())?;

    let config = create_config(&temp_dir_path, "secret");
    let config_path = temp_dir_path.join("robotmk.json");
    write(&config_path, serde_json::to_string(&config)?)?;
    create_dir(results_directory(&temp_dir_path))?;
    write_results(&results_directory(&temp_dir_path), &config_path)?;

    let output = run_agent_plugin(&temp_dir_path)?;
    assert!(output.status.success());

    assert_eq!(
        String::from_utf8(output.stdout)?,
        format!(
            "<<<robotmk_config_v2:sep(0)>>>\n{}\n{}",
            serde_json::to_string(&ConfigSection::FileContent(serde_json::to_string(
                &create_config(&temp_dir_path, "***")
            )?))?,
            "<<<section:sep(0)>>>
{\"a\":\"a\",\"b\":123}
<<<<piggy>>>>
<<<piggyback_section:sep(0)>>>
{\"x\":true,\"y\":\"some-string\"}
<<<<>>>>
"
        )
    );
    assert!(output.stderr.is_empty());
    Ok(())
}

fn create_config(runtime_dir: &Utf8Path, secret_fields_value: &str) -> Config {
    Config {
        runtime_directory: runtime_dir.into(),
        rcc_config: RCCConfig {
            binary_path: "".into(),
            profile_config: RCCProfileConfig::Default,
            robocorp_home_base: "".into(),
        },
        conda_config: CondaConfig {
            micromamba_binary_path: "/micromamba".into(),
            base_directory: Utf8PathBuf::default(),
        },
        otlp_export: Some(OtlpExportConfig {
            protocol: OtlpExportProtocol::Http,
            host: "checkmk.example.com".into(),
            port: 4318,
            tls: None,
            basic_auth: Some(OtlpExportBasicAuth {
                username: "robotmk".into(),
                password: secret_fields_value.into(),
            }),
        }),
        plan_groups: vec![SequentialPlanGroup {
            plans: vec![PlanConfig {
                id: "plan".into(),
                source: Source::Manual {
                    base_dir: "/suite".into(),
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
                    environment_variables_rendered_obfuscated: vec![
                        RobotFrameworkObfuscatedEnvVar {
                            name: "SECRET".into(),
                            value: secret_fields_value.into(),
                        },
                    ],
                },
                execution_config: ExecutionConfig {
                    n_attempts_max: 1,
                    retry_strategy: RetryStrategy::Complete,
                    timeout: 10,
                },
                environment_config: EnvironmentConfig::System,
                session_config: SessionConfig::Current,
                working_directory_cleanup_config: WorkingDirectoryCleanupConfig::MaxExecutions(4),
                host: Host::Source,
                metadata: PlanMetadata {
                    application: "app".into(),
                    suite_name: "suite".into(),
                    variant: "".into(),
                },
            }],
            execution_interval: 60,
        }],
    }
}

fn write_results(results_dir: &Utf8Path, config_path: &Utf8Path) -> anyhow::Result<()> {
    let locker = Locker::new(config_path, None);
    let sub_dir = results_dir.join("sub");
    create_dir(&sub_dir)?;
    Section {
        a: "a".into(),
        b: 123,
    }
    .write(results_dir.join("section.json"), &locker)?;
    PiggybackSection {
        x: true,
        y: "some-string".into(),
    }
    .write(
        sub_dir.join("piggyback_section.json"),
        Host::Piggyback("piggy".into()),
        &locker,
    )?;
    Ok(())
}

#[derive(Serialize)]
struct Section {
    a: String,
    b: i64,
}

impl WriteSection for Section {
    fn name() -> &'static str {
        "section"
    }
}

#[derive(Serialize)]
struct PiggybackSection {
    x: bool,
    y: String,
}

impl WritePiggybackSection for PiggybackSection {
    fn name() -> &'static str {
        "piggyback_section"
    }
}

fn run_agent_plugin(config_dir: &Utf8Path) -> io::Result<Output> {
    let mut agent_plugin_cmd = cargo_bin_cmd!("robotmk_agent_plugin");
    agent_plugin_cmd.env("MK_CONFDIR", config_dir);
    agent_plugin_cmd.output()
}
