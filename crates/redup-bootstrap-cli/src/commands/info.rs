//! Команда `info`: сведения об инстансе и модулях.

use std::fmt::Write as _;
use std::time::Duration;

use redup_bootstrap_grpc::contracts::redup::bootstrap::v1::instance_info::{
    LoadAverageInfo, ModuleInfo,
};
use redup_cliar::{Command, Context, Error, Result};
use redup_primitives::Address;

use crate::common::{DEFAULT_ADDRESS, call_context, factory, format, parse_address};

/// Аргументы `info`.
#[derive(Debug, clap::Args, schemars::JsonSchema)]
pub(crate) struct InfoArgs {
    /// Instance address.
    #[arg(default_value = DEFAULT_ADDRESS, value_parser = parse_address)]
    #[schemars(with = "String")]
    pub address: Address,
    /// Print configurations.
    #[arg(long)]
    pub configs: bool,
}

impl Command for InfoArgs {
    async fn run(self, context: Context) -> Result<()> {
        let mut info = factory(Duration::from_secs(15), Duration::from_secs(15 * 60))
            .info(&self.address)
            .map_err(|error| Error::internal(error.to_string()))?;
        let response = info
            .explain(&call_context(&context))
            .await
            .map_err(|error| Error::internal(error.to_string()))?;

        let bootstrap = response.bootstrap.as_ref();
        let mut text = String::new();
        let _ = writeln!(
            text,
            "InstanceId: {}, inc:{}, out:{}, w:{}",
            response.instance_id,
            load(response.incoming_load_average.as_ref()),
            load(response.outgoing_load_average.as_ref()),
            load(response.work_load_average.as_ref())
        );
        if let Some(bootstrap) = bootstrap {
            let _ = writeln!(
                text,
                "Bootstrap: Version:{}, BuildTime:{}, UpTime:{}",
                bootstrap.version,
                format::timestamp(bootstrap.build_time.as_ref()),
                format::long_duration(bootstrap.up_time.as_ref())
            );
        } else {
            let _ = writeln!(text, "Bootstrap: Version:, BuildTime:, UpTime:");
        }
        text.push_str("Modules:");
        for module in &response.modules {
            text.push('\n');
            render_module(&mut text, module, bootstrap);
        }
        tracing::info!("{text}");

        if self.configs {
            for (name, value) in &response.configs {
                tracing::info!("Configuration of '{name}' is:\n{value}");
            }
        }
        Ok(())
    }
}

/// Средняя нагрузка в записи для человека.
fn load(load: Option<&LoadAverageInfo>) -> String {
    match load {
        Some(load) => format!("({:.3}, {:.3}, {:.3})", load.load1, load.load5, load.load15),
        None => "n/a".to_owned(),
    }
}

/// Строка модуля.
fn render_module(
    text: &mut String,
    module: &ModuleInfo,
    bootstrap: Option<
        &redup_bootstrap_grpc::contracts::redup::bootstrap::v1::instance_info::BootstrapInfo,
    >,
) {
    let as_bootstrap = bootstrap.is_some_and(|bootstrap| {
        module.version == bootstrap.version && module.build_time == bootstrap.build_time
    });
    if as_bootstrap {
        let _ = write!(text, "  {} (bts)", module.name);
    } else {
        let _ = write!(
            text,
            "  {}\tv{} b:{} {}",
            module.name,
            module.version,
            format::date(module.build_time.as_ref()),
            module.maintainers.join(", ")
        );
    }
    if module.running_requests != 0 {
        let _ = write!(text, "\treqs:{}", module.running_requests);
    }
    if !module.exposed_grpc_services.is_empty() {
        let _ = write!(
            text,
            "\n    GRPC: {}",
            module.exposed_grpc_services.join(", ")
        );
    }
    let rest: Vec<&str> = module
        .exposed_rest_endpoints
        .iter()
        .map(String::as_str)
        .filter(|path| *path != "/")
        .map(|path| path.trim_end_matches('/'))
        .collect();
    if !rest.is_empty() {
        let _ = write!(text, "\n    REST: {}", rest.join(", "));
    }
    for problem in &module.problems {
        let _ = write!(text, "\n      {problem}");
    }
    let mut details: Vec<_> = module.details.iter().collect();
    details.sort_by(|left, right| left.0.cmp(right.0));
    for (key, value) in details {
        let _ = write!(text, "\n    {key}: {value}");
    }
}
