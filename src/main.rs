use std::env;
use std::io::{self, BufRead, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use minisql::Banco;

fn main() -> ExitCode {
    let pasta = env::args().nth(1).map(PathBuf::from).unwrap_or_else(|| PathBuf::from("dados"));
    let mut banco = Banco::new();
    match banco.carregar_pasta(&pasta) {
        Ok(n) => eprintln!("{n} tabela(s) carregada(s) de {}", pasta.display()),
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::FAILURE;
        }
    }
    eprintln!("tabelas: {}", banco.tabelas().join(", "));
    eprintln!("digite uma consulta SELECT (ou 'sair'):");

    let stdin = io::stdin();
    for linha in stdin.lock().lines() {
        let Ok(linha) = linha else { break };
        let sql = linha.trim();
        if sql.is_empty() {
            continue;
        }
        if sql.eq_ignore_ascii_case("sair") {
            break;
        }
        match banco.executar(sql) {
            Ok(r) => {
                println!("{}", r.colunas.join(" | "));
                for l in &r.linhas {
                    println!("{}", l.join(" | "));
                }
                println!("({} linha(s))", r.linhas.len());
            }
            Err(e) => eprintln!("{e}"),
        }
        let _ = io::stdout().flush();
    }
    ExitCode::SUCCESS
}
