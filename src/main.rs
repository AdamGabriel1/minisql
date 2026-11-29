//! minisql: consulta SQL (SELECT) sobre arquivos CSV de uma pasta.
//!
//!   minisql [pasta] [-c "SELECT ..."] [--csv | --json]
//!
//! Sem -c, abre um prompt: uma consulta por linha, `.tabelas`, `.colunas <tabela>`, `sair`.

use std::env;
use std::io::{self, BufRead, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use minisql::{Banco, Resultado};

const AJUDA: &str = "uso: minisql [pasta] [-c \"SELECT ...\"] [--csv | --json]

  pasta       pasta com os CSVs (padrão: dados). Cada arquivo vira uma tabela.
  -c CONSULTA executa uma consulta e sai (útil em scripts)
  --csv        saída em CSV
  --json       saída em JSON (array de objetos)

No prompt:
  .tabelas            lista as tabelas
  .colunas <tabela>   lista as colunas de uma tabela
  sair                encerra

Exemplos:
  SELECT cidade, COUNT(*), AVG(saldo) FROM clientes GROUP BY cidade
  SELECT nome FROM clientes WHERE saldo >= 100 ORDER BY saldo DESC LIMIT 5";

#[derive(Clone, Copy, PartialEq)]
enum Formato {
    Tabela,
    Csv,
    Json,
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let mut pasta = PathBuf::from("dados");
    let mut consulta: Option<String> = None;
    let mut formato = Formato::Tabela;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "-h" | "--ajuda" | "--help" => {
                println!("{AJUDA}");
                return ExitCode::SUCCESS;
            }
            "-c" => match it.next() {
                Some(c) => consulta = Some(c.clone()),
                None => return erro("-c precisa de uma consulta"),
            },
            "--csv" => formato = Formato::Csv,
            "--json" => formato = Formato::Json,
            outro if outro.starts_with('-') => {
                return erro(&format!("opção desconhecida: {outro} (use -h)"))
            }
            outro => pasta = PathBuf::from(outro),
        }
    }

    let mut banco = Banco::new();
    let n = match banco.carregar_pasta(&pasta) {
        Ok(n) => n,
        Err(e) => return erro(&e.to_string()),
    };

    if let Some(sql) = consulta {
        return match banco.executar(&sql) {
            Ok(r) => {
                imprimir(&r, formato);
                ExitCode::SUCCESS
            }
            Err(e) => erro(&e.to_string()),
        };
    }

    eprintln!(
        "{n} tabela(s) carregada(s) de {}: {}",
        pasta.display(),
        banco.tabelas().join(", ")
    );
    eprintln!("digite uma consulta SELECT, .tabelas, .colunas <tabela> ou 'sair'");
    let stdin = io::stdin();
    for linha in stdin.lock().lines() {
        let Ok(linha) = linha else { break };
        let entrada = linha.trim();
        if entrada.is_empty() {
            continue;
        }
        if entrada.eq_ignore_ascii_case("sair") {
            break;
        }
        if let Some(t) = entrada.strip_prefix(".colunas") {
            match banco.colunas(t.trim()) {
                Some(cols) => println!("{}", cols.join(", ")),
                None => eprintln!("tabela não encontrada: {}", t.trim()),
            }
            continue;
        }
        if entrada == ".tabelas" {
            println!("{}", banco.tabelas().join(", "));
            continue;
        }
        match banco.executar(entrada) {
            Ok(r) => {
                imprimir(&r, formato);
                if formato == Formato::Tabela {
                    println!("({} linha(s))", r.linhas.len());
                }
            }
            Err(e) => eprintln!("{e}"),
        }
        let _ = io::stdout().flush();
    }
    ExitCode::SUCCESS
}

fn erro(msg: &str) -> ExitCode {
    eprintln!("minisql: {msg}");
    ExitCode::FAILURE
}

fn imprimir(r: &Resultado, formato: Formato) {
    match formato {
        Formato::Tabela => {
            println!("{}", r.colunas.join(" | "));
            for l in &r.linhas {
                println!("{}", l.join(" | "));
            }
        }
        Formato::Csv => {
            println!(
                "{}",
                r.colunas
                    .iter()
                    .map(|c| csv(c))
                    .collect::<Vec<_>>()
                    .join(",")
            );
            for l in &r.linhas {
                println!("{}", l.iter().map(|c| csv(c)).collect::<Vec<_>>().join(","));
            }
        }
        Formato::Json => {
            let objetos: Vec<String> = r
                .linhas
                .iter()
                .map(|l| {
                    let pares: Vec<String> = r
                        .colunas
                        .iter()
                        .zip(l)
                        .map(|(c, v)| format!("{}:{}", json(c), json_valor(v)))
                        .collect();
                    format!("{{{}}}", pares.join(","))
                })
                .collect();
            println!("[{}]", objetos.join(","));
        }
    }
}

/// Campo CSV: entre aspas se tiver vírgula, aspas ou quebra de linha.
fn csv(s: &str) -> String {
    if s.contains([',', '"', '\n']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

fn json(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Números viram números no JSON; o resto vira texto.
fn json_valor(v: &str) -> String {
    match v.parse::<f64>() {
        Ok(n) if n.is_finite() && !v.trim().is_empty() && !v.starts_with('+') => v.to_string(),
        _ if v.is_empty() => "null".into(),
        _ => json(v),
    }
}
