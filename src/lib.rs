//! minisql: executa um subconjunto de SQL (SELECT) sobre tabelas carregadas de CSV.
//!
//! Sintaxe suportada:
//! `SELECT (* | col1, col2, ...) FROM tabela
//!  [WHERE col op valor [AND col op valor ...]]
//!  [ORDER BY col [ASC|DESC]]
//!  [LIMIT n]`
//! com `op` em `=`, `!=`, `<`, `<=`, `>`, `>=`. Valores entre aspas simples são texto.
//! Comparações são numéricas quando os dois lados são números.

use std::cmp::Ordering;
use std::collections::HashMap;
use std::fmt;
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, PartialEq)]
pub enum Erro {
    Sintaxe(String),
    TabelaInexistente(String),
    ColunaInexistente(String),
    Io(String),
}

impl fmt::Display for Erro {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Erro::Sintaxe(m) => write!(f, "erro de sintaxe: {m}"),
            Erro::TabelaInexistente(t) => write!(f, "tabela não encontrada: {t}"),
            Erro::ColunaInexistente(c) => write!(f, "coluna não encontrada: {c}"),
            Erro::Io(m) => write!(f, "erro de leitura: {m}"),
        }
    }
}

impl std::error::Error for Erro {}

pub type Result<T> = std::result::Result<T, Erro>;

/// Tabela em memória: nomes das colunas e linhas de texto.
#[derive(Debug, Clone, PartialEq)]
pub struct Tabela {
    pub nome: String,
    pub colunas: Vec<String>,
    pub linhas: Vec<Vec<String>>,
}

impl Tabela {
    /// Lê um CSV com cabeçalho na primeira linha.
    pub fn from_csv(nome: &str, conteudo: &str) -> Result<Self> {
        let mut linhas_csv = conteudo.lines().filter(|l| !l.trim().is_empty());
        let cabecalho = linhas_csv
            .next()
            .ok_or_else(|| Erro::Sintaxe(format!("CSV vazio: {nome}")))?;
        let colunas = parse_csv_linha(cabecalho);
        let linhas = linhas_csv.map(parse_csv_linha).collect();
        Ok(Tabela { nome: nome.to_string(), colunas, linhas })
    }

    fn indice(&self, coluna: &str) -> Result<usize> {
        self.colunas
            .iter()
            .position(|c| c.eq_ignore_ascii_case(coluna))
            .ok_or_else(|| Erro::ColunaInexistente(coluna.to_string()))
    }
}

/// Divide uma linha CSV respeitando aspas duplas e `""` como escape.
pub fn parse_csv_linha(linha: &str) -> Vec<String> {
    let mut campos = Vec::new();
    let mut atual = String::new();
    let mut entre_aspas = false;
    let mut chars = linha.chars().peekable();
    while let Some(c) = chars.next() {
        match (c, entre_aspas) {
            ('"', true) if chars.peek() == Some(&'"') => {
                atual.push('"');
                chars.next();
            }
            ('"', _) => entre_aspas = !entre_aspas,
            (',', false) => campos.push(std::mem::take(&mut atual).trim().to_string()),
            (c, _) => atual.push(c),
        }
    }
    campos.push(atual.trim().to_string());
    campos
}

/// Operadores de comparação.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Op {
    Igual,
    Diferente,
    Menor,
    MenorIgual,
    Maior,
    MaiorIgual,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Condicao {
    pub coluna: String,
    pub op: Op,
    pub valor: String,
}

/// Consulta já analisada.
#[derive(Debug, Clone, PartialEq)]
pub struct Consulta {
    /// `None` significa `*`.
    pub colunas: Option<Vec<String>>,
    pub tabela: String,
    pub condicoes: Vec<Condicao>,
    pub ordenar: Option<(String, bool)>, // (coluna, descendente)
    pub limite: Option<usize>,
}

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Palavra(String),
    Texto(String),
    Simbolo(String),
}

fn tokenizar(sql: &str) -> Result<Vec<Token>> {
    let mut tokens = Vec::new();
    let mut chars = sql.chars().peekable();
    while let Some(&c) = chars.peek() {
        if c.is_whitespace() {
            chars.next();
        } else if c == '\'' {
            chars.next();
            let mut texto = String::new();
            loop {
                match chars.next() {
                    Some('\'') if chars.peek() == Some(&'\'') => {
                        texto.push('\'');
                        chars.next();
                    }
                    Some('\'') => break,
                    Some(ch) => texto.push(ch),
                    None => return Err(Erro::Sintaxe("texto sem fechamento".into())),
                }
            }
            tokens.push(Token::Texto(texto));
        } else if matches!(c, '<' | '>' | '=' | '!') {
            let mut op = String::from(c);
            chars.next();
            if let Some(&'=') = chars.peek() {
                op.push('=');
                chars.next();
            }
            tokens.push(Token::Simbolo(op));
        } else if c == ',' || c == '*' {
            tokens.push(Token::Simbolo(c.to_string()));
            chars.next();
        } else {
            let mut palavra = String::new();
            while let Some(&ch) = chars.peek() {
                if ch.is_whitespace() || matches!(ch, '\'' | '<' | '>' | '=' | '!' | ',' | '*') {
                    break;
                }
                palavra.push(ch);
                chars.next();
            }
            tokens.push(Token::Palavra(palavra));
        }
    }
    Ok(tokens)
}

/// Analisa uma string SQL em `Consulta`.
pub fn parse(sql: &str) -> Result<Consulta> {
    let tokens = tokenizar(sql)?;
    let mut pos = 0;

    fn proximo<'a>(tokens: &'a [Token], pos: &mut usize) -> Option<&'a Token> {
        let t = tokens.get(*pos);
        *pos += 1;
        t
    }
    fn espera_palavra(tokens: &[Token], pos: &mut usize, esperada: &str) -> Result<()> {
        match proximo(tokens, pos) {
            Some(Token::Palavra(p)) if p.eq_ignore_ascii_case(esperada) => Ok(()),
            outro => Err(Erro::Sintaxe(format!("esperado {esperada}, veio {outro:?}"))),
        }
    }
    fn ident(tokens: &[Token], pos: &mut usize) -> Result<String> {
        match proximo(tokens, pos) {
            Some(Token::Palavra(p)) => Ok(p.clone()),
            outro => Err(Erro::Sintaxe(format!("nome esperado, veio {outro:?}"))),
        }
    }
    fn eh_palavra(tokens: &[Token], pos: usize, palavra: &str) -> bool {
        matches!(tokens.get(pos), Some(Token::Palavra(p)) if p.eq_ignore_ascii_case(palavra))
    }

    espera_palavra(&tokens, &mut pos, "SELECT")?;

    let colunas = if matches!(tokens.get(pos), Some(Token::Simbolo(s)) if s == "*") {
        pos += 1;
        None
    } else {
        let mut lista = vec![ident(&tokens, &mut pos)?];
        while matches!(tokens.get(pos), Some(Token::Simbolo(s)) if s == ",") {
            pos += 1;
            lista.push(ident(&tokens, &mut pos)?);
        }
        Some(lista)
    };

    espera_palavra(&tokens, &mut pos, "FROM")?;
    let tabela = ident(&tokens, &mut pos)?;

    let mut condicoes = Vec::new();
    if eh_palavra(&tokens, pos, "WHERE") {
        pos += 1;
        loop {
            let coluna = ident(&tokens, &mut pos)?;
            let op = match proximo(&tokens, &mut pos) {
                Some(Token::Simbolo(s)) => match s.as_str() {
                    "=" => Op::Igual,
                    "!=" | "<>" => Op::Diferente,
                    "<" => Op::Menor,
                    "<=" => Op::MenorIgual,
                    ">" => Op::Maior,
                    ">=" => Op::MaiorIgual,
                    _ => return Err(Erro::Sintaxe(format!("operador desconhecido: {s}"))),
                },
                outro => return Err(Erro::Sintaxe(format!("operador esperado, veio {outro:?}"))),
            };
            let valor = match proximo(&tokens, &mut pos) {
                Some(Token::Texto(t)) | Some(Token::Palavra(t)) => t.clone(),
                outro => return Err(Erro::Sintaxe(format!("valor esperado, veio {outro:?}"))),
            };
            condicoes.push(Condicao { coluna, op, valor });
            if eh_palavra(&tokens, pos, "AND") {
                pos += 1;
            } else {
                break;
            }
        }
    }

    let mut ordenar = None;
    if eh_palavra(&tokens, pos, "ORDER") {
        pos += 1;
        espera_palavra(&tokens, &mut pos, "BY")?;
        let coluna = ident(&tokens, &mut pos)?;
        let desc = if eh_palavra(&tokens, pos, "DESC") {
            pos += 1;
            true
        } else {
            if eh_palavra(&tokens, pos, "ASC") {
                pos += 1;
            }
            false
        };
        ordenar = Some((coluna, desc));
    }

    let mut limite = None;
    if eh_palavra(&tokens, pos, "LIMIT") {
        pos += 1;
        let n = ident(&tokens, &mut pos)?;
        limite = Some(
            n.parse::<usize>()
                .map_err(|_| Erro::Sintaxe(format!("LIMIT inválido: {n}")))?,
        );
    }

    if pos < tokens.len() {
        return Err(Erro::Sintaxe(format!("conteúdo inesperado: {:?}", tokens[pos])));
    }

    Ok(Consulta { colunas, tabela, condicoes, ordenar, limite })
}

/// Compara dois valores: numericamente se ambos forem números, senão como texto.
fn comparar(a: &str, b: &str) -> Ordering {
    match (a.parse::<f64>(), b.parse::<f64>()) {
        (Ok(x), Ok(y)) => x.partial_cmp(&y).unwrap_or(Ordering::Equal),
        _ => a.cmp(b),
    }
}

fn testa(op: Op, ordem: Ordering) -> bool {
    match op {
        Op::Igual => ordem == Ordering::Equal,
        Op::Diferente => ordem != Ordering::Equal,
        Op::Menor => ordem == Ordering::Less,
        Op::MenorIgual => ordem != Ordering::Greater,
        Op::Maior => ordem == Ordering::Greater,
        Op::MaiorIgual => ordem != Ordering::Less,
    }
}

/// Resultado de uma consulta: cabeçalho e linhas.
#[derive(Debug, Clone, PartialEq)]
pub struct Resultado {
    pub colunas: Vec<String>,
    pub linhas: Vec<Vec<String>>,
}

/// Mantém tabelas carregadas e executa consultas.
#[derive(Default)]
pub struct Banco {
    tabelas: HashMap<String, Tabela>,
}

impl Banco {
    pub fn new() -> Self {
        Self::default()
    }

    /// Carrega todos os arquivos `*.csv` de uma pasta; o nome da tabela é o nome do arquivo.
    pub fn carregar_pasta(&mut self, pasta: &Path) -> Result<usize> {
        let entradas = fs::read_dir(pasta).map_err(|e| Erro::Io(e.to_string()))?;
        let mut total = 0;
        for entrada in entradas {
            let caminho = entrada.map_err(|e| Erro::Io(e.to_string()))?.path();
            if caminho.extension().and_then(|e| e.to_str()) != Some("csv") {
                continue;
            }
            let nome = caminho.file_stem().and_then(|s| s.to_str()).unwrap_or_default();
            let conteudo = fs::read_to_string(&caminho).map_err(|e| Erro::Io(e.to_string()))?;
            self.adicionar(Tabela::from_csv(nome, &conteudo)?);
            total += 1;
        }
        Ok(total)
    }

    pub fn adicionar(&mut self, tabela: Tabela) {
        self.tabelas.insert(tabela.nome.to_lowercase(), tabela);
    }

    pub fn tabelas(&self) -> Vec<&str> {
        let mut nomes: Vec<&str> = self.tabelas.values().map(|t| t.nome.as_str()).collect();
        nomes.sort();
        nomes
    }

    pub fn executar(&self, sql: &str) -> Result<Resultado> {
        let consulta = parse(sql)?;
        let tabela = self
            .tabelas
            .get(&consulta.tabela.to_lowercase())
            .ok_or_else(|| Erro::TabelaInexistente(consulta.tabela.clone()))?;

        let condicoes = consulta
            .condicoes
            .iter()
            .map(|c| Ok((tabela.indice(&c.coluna)?, c)))
            .collect::<Result<Vec<_>>>()?;

        let mut linhas: Vec<&Vec<String>> = tabela
            .linhas
            .iter()
            .filter(|l| {
                condicoes
                    .iter()
                    .all(|(i, c)| testa(c.op, comparar(&l[*i], &c.valor)))
            })
            .collect();

        if let Some((coluna, desc)) = &consulta.ordenar {
            let i = tabela.indice(coluna)?;
            linhas.sort_by(|a, b| {
                let ord = comparar(&a[i], &b[i]);
                if *desc { ord.reverse() } else { ord }
            });
        }

        if let Some(n) = consulta.limite {
            linhas.truncate(n);
        }

        let (colunas, indices) = match &consulta.colunas {
            None => (tabela.colunas.clone(), (0..tabela.colunas.len()).collect()),
            Some(nomes) => {
                let idx = nomes
                    .iter()
                    .map(|n| tabela.indice(n))
                    .collect::<Result<Vec<_>>>()?;
                (nomes.clone(), idx)
            }
        };

        let linhas = linhas
            .into_iter()
            .map(|l| indices.iter().map(|&i| l[i].clone()).collect())
            .collect();

        Ok(Resultado { colunas, linhas })
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn banco() -> Banco {
        let mut b = Banco::new();
        b.adicionar(
            Tabela::from_csv(
                "clientes",
                "id,nome,cidade,saldo\n1,Ana,Maués,150.5\n2,\"Silva, Bruno\",Manaus,20\n3,Carla,Maués,900\n",
            )
            .unwrap(),
        );
        b
    }

    #[test]
    fn csv_com_virgula_entre_aspas() {
        assert_eq!(parse_csv_linha("1,\"a, b\",c"), vec!["1", "a, b", "c"]);
    }

    #[test]
    fn select_todas_as_colunas() {
        let r = banco().executar("SELECT * FROM clientes").unwrap();
        assert_eq!(r.colunas.len(), 4);
        assert_eq!(r.linhas.len(), 3);
    }

    #[test]
    fn where_com_texto_e_and() {
        let r = banco()
            .executar("select nome from clientes where cidade = 'Maués' and saldo > 100")
            .unwrap();
        assert_eq!(r.linhas, vec![vec!["Ana"], vec!["Carla"]]);
    }

    #[test]
    fn comparacao_numerica_nao_textual() {
        // "20" < "150" como texto seria falso ("2" > "1"); como número é verdadeiro.
        let r = banco().executar("SELECT nome FROM clientes WHERE saldo < 150").unwrap();
        assert_eq!(r.linhas, vec![vec!["Silva, Bruno"]]);
    }

    #[test]
    fn order_by_desc_e_limit() {
        let r = banco()
            .executar("SELECT nome, saldo FROM clientes ORDER BY saldo DESC LIMIT 2")
            .unwrap();
        assert_eq!(r.linhas.len(), 2);
        assert_eq!(r.linhas[0][0], "Carla");
    }

    #[test]
    fn erros_claros() {
        assert!(matches!(
            banco().executar("SELECT * FROM nada"),
            Err(Erro::TabelaInexistente(_))
        ));
        assert!(matches!(
            banco().executar("SELECT x FROM clientes"),
            Err(Erro::ColunaInexistente(_))
        ));
        assert!(matches!(banco().executar("SELEC * FROM clientes"), Err(Erro::Sintaxe(_))));
    }
}
