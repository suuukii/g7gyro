use std::{path::PathBuf, time::Duration};

pub const USAGE: &str = "uso: g7gyro-svc --console [opções]

  --dump             mostra o movimento em tempo real
  --seconds <n>      encerra sozinho depois de n segundos
  --config <arquivo> usa outro arquivo de configuração
  --capture <arq>    grava a telemetria bruta num arquivo .bin
  --stats <arq>      grava as medições (taxa, memória, CPU, latência) em JSON";

#[derive(Debug, Default, PartialEq)]
pub struct Options {
    pub dump: bool,
    pub duration: Option<Duration>,
    pub config: Option<PathBuf>,
    pub capture: Option<PathBuf>,
    pub stats: Option<PathBuf>,
}

impl Options {
    pub fn parse(mut args: impl Iterator<Item = String>) -> Result<Self, String> {
        let mut options = Self::default();
        let mut console = false;
        while let Some(arg) = args.next() {
            let mut value = || args.next().ok_or_else(|| format!("{arg} precisa de um valor"));
            match arg.as_str() {
                "--console" => console = true,
                "--dump" => options.dump = true,
                "--seconds" => {
                    let text = value()?;
                    let seconds = text.parse().map_err(|_| format!("número inválido: {text}"))?;
                    options.duration = Some(Duration::from_secs(seconds));
                }
                "--config" => options.config = Some(value()?.into()),
                "--capture" => options.capture = Some(value()?.into()),
                "--stats" => options.stats = Some(value()?.into()),
                _ => return Err(format!("opção desconhecida: {arg}\n\n{USAGE}")),
            }
        }
        if console { Ok(options) } else { Err(USAGE.into()) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(line: &str) -> Result<Options, String> {
        Options::parse(line.split_whitespace().map(String::from))
    }

    #[test]
    fn parses_options() {
        let options = parse("--console --dump --seconds 5 --stats s.json").unwrap();
        assert!(options.dump);
        assert_eq!(options.duration, Some(Duration::from_secs(5)));
        assert_eq!(options.stats, Some("s.json".into()));
        for bad in ["", "--dump", "--console --seconds", "--console --seconds x", "--console -x"] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }
}
