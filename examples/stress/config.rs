use bevy::prelude::Resource;

#[derive(Resource, Clone, Copy, Debug)]
pub(crate) struct BenchConfig {
    pub entities: usize,
    pub phases: usize,
    pub min_behaviors: usize,
    pub max_behaviors: usize,
    pub offset: usize,
}

impl Default for BenchConfig {
    fn default() -> Self {
        Self {
            entities: 1024,
            phases: 8,
            min_behaviors: 1,
            max_behaviors: 4,
            offset: 1,
        }
    }
}

impl BenchConfig {
    pub(crate) fn from_env(command_hint: &str) -> Self {
        Self::from_env_with_default_entities(command_hint, Self::default().entities)
    }

    pub(crate) fn from_env_with_default_entities(
        command_hint: &str,
        default_entities: usize,
    ) -> Self {
        match Self::parse(std::env::args().skip(1), command_hint, default_entities) {
            Ok(config) => config,
            Err(error) => {
                eprintln!("{error}");
                eprintln!();
                eprintln!("{}", Self::usage(command_hint, default_entities));
                std::process::exit(2);
            }
        }
    }

    fn parse(
        args: impl IntoIterator<Item = String>,
        command_hint: &str,
        default_entities: usize,
    ) -> Result<Self, String> {
        let mut config = Self {
            entities: default_entities,
            ..Self::default()
        };
        let mut args = args.into_iter().peekable();

        while let Some(arg) = args.next() {
            let (flag, value) = split_flag_value(&arg);

            match flag.as_str() {
                "-h" | "--help" => return Err(Self::usage(command_hint, default_entities)),
                "-e" | "--entities" => {
                    config.entities = parse_arg_value(&mut args, value, "entities")?
                }
                "-p" | "--phases" => config.phases = parse_arg_value(&mut args, value, "phases")?,
                "-m" | "--min" | "--min-per-phase" => {
                    config.min_behaviors =
                        parse_arg_value(&mut args, value, "min behaviors per phase")?
                }
                "-x" | "--max" | "--max-per-phase" => {
                    config.max_behaviors =
                        parse_arg_value(&mut args, value, "max behaviors per phase")?
                }
                "-o" | "--offset" => config.offset = parse_arg_value(&mut args, value, "offset")?,
                _ => {}
            }
        }

        config.validate()?;
        Ok(config)
    }

    fn validate(self) -> Result<Self, String> {
        if self.entities == 0 {
            return Err("`--entities` must be greater than zero".to_string());
        }

        if self.phases == 0 {
            return Err("`--phases` must be greater than zero".to_string());
        }

        if self.min_behaviors > self.max_behaviors {
            return Err("`--min` cannot be greater than `--max`".to_string());
        }

        if self.max_behaviors > 4 {
            return Err(
                "`--max` cannot exceed 4 because the benchmark defines four behavior types"
                    .to_string(),
            );
        }

        Ok(self)
    }

    fn usage(command_hint: &str, default_entities: usize) -> String {
        format!(
            "usage:\n  {command_hint} -- \\\n    --entities {default_entities} --phases 8 --min 1 --max 4 --offset 1\n\nflags:\n  --entities, -e          number of entities to spawn (must be > 0)\n  --phases, -p            number of phases in the looping plan (must be > 0)\n  --min, -m               minimum behaviors per phase (0..=4)\n  --max, -x               maximum behaviors per phase (0..=4)\n  --offset, -o            initial phase offset stride between entities"
        )
    }
}

fn split_flag_value(arg: &str) -> (String, Option<String>) {
    if let Some((flag, value)) = arg.split_once('=') {
        (flag.to_string(), Some(value.to_string()))
    } else {
        (arg.to_string(), None)
    }
}

fn parse_arg_value<I>(
    args: &mut core::iter::Peekable<I>,
    inline_value: Option<String>,
    label: &str,
) -> Result<usize, String>
where
    I: Iterator<Item = String>,
{
    let value = match inline_value {
        Some(value) => value,
        None => args
            .next()
            .ok_or_else(|| format!("missing value for `{label}`"))?,
    };

    value
        .parse::<usize>()
        .map_err(|_| format!("invalid {label}: `{value}`"))
}
