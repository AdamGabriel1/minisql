//! minisql: executa um subconjunto de SQL (SELECT) sobre tabelas carregadas de CSV.
//!
//! Sintaxe suportada:
//! `SELECT itens FROM tabela
//!  [WHERE col op valor [AND col op valor ...]]
//!  [GROUP BY col]
//!  [ORDER BY col|apelido [ASC|DESC]]
//!  [LIMIT n]`
//! onde `itens` é `*`, colunas ou funções de agregação: `COUNT(*)`, `COUNT(col)`,
//! `SUM(col)`, `AVG(col)`, `MIN(col)`, `MAX(col)`.
//! `op` é `=`, `!=`, `<>`, `<`, `<=`, `>`, `>=`. Valores entre aspas simples são texto.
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
        Ok(Tabela {
            nome: nome.to_string(),
            colunas,
            linhas,
        })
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

/// Funções de agregação suportadas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Agregado {
    Contar,
    Somar,
    Media,
    Minimo,
    Maximo,
}

/// Um item da lista SELECT.
#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    Coluna(String),
    /// `coluna` é None apenas em COUNT(*).
    Agregado {
        funcao: Agregado,
        coluna: Option<String>,
    },
}

impl Item {
    /// Nome do item como aparece no cabeçalho do resultado.
    pub fn nome(&self) -> String {
        match self {
            Item::Coluna(c) => c.clone(),
            Item::Agregado { funcao, coluna } => {
                let f = match funcao {
                    Agregado::Contar => "COUNT",
                    Agregado::Somar => "SUM",
                    Agregado::Media => "AVG",
                    Agregado::Minimo => "MIN",
                    Agregado::Maximo => "MAX",
                };
                format!("{f}({})", coluna.as_deref().unwrap_or("*"))
            }
        }
    }
}

/// Consulta já analisada.
#[derive(Debug, Clone, PartialEq)]
pub struct Consulta {
    /// `None` significa `*`.
    pub itens: Option<Vec<Item>>,
    pub tabela: String,
    pub condicoes: Vec<Condicao>,
    pub agrupar: Option<String>,
    pub ordenar: Option<(String, bool)>, // (coluna ou nome do item, descendente)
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
            if let Some(&'=') | Some(&'>') = chars.peek() {
                op.push(chars.next().unwrap());
            }
            tokens.push(Token::Simbolo(op));
        } else if matches!(c, ',' | '*' | '(' | ')') {
            tokens.push(Token::Simbolo(c.to_string()));
            chars.next();
        } else {
            let mut palavra = String::new();
            while let Some(&ch) = chars.peek() {
                if ch.is_whitespace()
                    || matches!(ch, '\'' | '<' | '>' | '=' | '!' | ',' | '*' | '(' | ')')
                {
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

fn funcao_de(nome: &str) -> Option<Agregado> {
    match nome.to_ascii_uppercase().as_str() {
        "COUNT" => Some(Agregado::Contar),
        "SUM" => Some(Agregado::Somar),
        "AVG" => Some(Agregado::Media),
        "MIN" => Some(Agregado::Minimo),
        "MAX" => Some(Agregado::Maximo),
        _ => None,
    }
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
            outro => Err(Erro::Sintaxe(format!(
                "esperado {esperada}, veio {outro:?}"
            ))),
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
    fn eh_simbolo(tokens: &[Token], pos: usize, simbolo: &str) -> bool {
        matches!(tokens.get(pos), Some(Token::Simbolo(s)) if s == simbolo)
    }

    fn item(tokens: &[Token], pos: &mut usize) -> Result<Item> {
        let nome = ident(tokens, pos)?;
        if eh_simbolo(tokens, *pos, "(") {
            let funcao = funcao_de(&nome)
                .ok_or_else(|| Erro::Sintaxe(format!("função desconhecida: {nome}")))?;
            *pos += 1;
            let coluna = if eh_simbolo(tokens, *pos, "*") {
                *pos += 1;
                None
            } else {
                Some(ident(tokens, pos)?)
            };
            if !eh_simbolo(tokens, *pos, ")") {
                return Err(Erro::Sintaxe("esperado ')' depois do argumento".into()));
            }
            *pos += 1;
            if coluna.is_none() && funcao != Agregado::Contar {
                return Err(Erro::Sintaxe(format!(
                    "{nome}(*) não é válido: use uma coluna"
                )));
            }
            return Ok(Item::Agregado { funcao, coluna });
        }
        Ok(Item::Coluna(nome))
    }

    espera_palavra(&tokens, &mut pos, "SELECT")?;

    let itens = if eh_simbolo(&tokens, pos, "*") {
        pos += 1;
        None
    } else {
        let mut lista = vec![item(&tokens, &mut pos)?];
        while eh_simbolo(&tokens, pos, ",") {
            pos += 1;
            lista.push(item(&tokens, &mut pos)?);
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

    let mut agrupar = None;
    if eh_palavra(&tokens, pos, "GROUP") {
        pos += 1;
        espera_palavra(&tokens, &mut pos, "BY")?;
        agrupar = Some(ident(&tokens, &mut pos)?);
    }

    let mut ordenar = None;
    if eh_palavra(&tokens, pos, "ORDER") {
        pos += 1;
        espera_palavra(&tokens, &mut pos, "BY")?;
        let nome = item(&tokens, &mut pos)?.nome();
        let desc = if eh_palavra(&tokens, pos, "DESC") {
            pos += 1;
            true
        } else {
            if eh_palavra(&tokens, pos, "ASC") {
                pos += 1;
            }
            false
        };
        ordenar = Some((nome, desc));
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
        return Err(Erro::Sintaxe(format!(
            "conteúdo inesperado: {:?}",
            tokens[pos]
        )));
    }

    Ok(Consulta {
        itens,
        tabela,
        condicoes,
        agrupar,
        ordenar,
        limite,
    })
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
            let nome = caminho
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or_default();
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

    /// Colunas de uma tabela, ou None se ela não existe.
    pub fn colunas(&self, tabela: &str) -> Option<&[String]> {
        self.tabelas
            .get(&tabela.to_lowercase())
            .map(|t| t.colunas.as_slice())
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

        let filtradas: Vec<&Vec<String>> = tabela
            .linhas
            .iter()
            .filter(|l| {
                condicoes
                    .iter()
                    .all(|(i, c)| testa(c.op, comparar(&l[*i], &c.valor)))
            })
            .collect();

        let itens = consulta.itens.clone().unwrap_or_else(|| {
            tabela
                .colunas
                .iter()
                .map(|c| Item::Coluna(c.clone()))
                .collect()
        });
        let tem_agregado = itens.iter().any(|i| matches!(i, Item::Agregado { .. }));

        let (colunas, mut linhas) = if tem_agregado || consulta.agrupar.is_some() {
            agregar(tabela, &itens, consulta.agrupar.as_deref(), filtradas)?
        } else {
            let mut linhas = filtradas;
            if let Some((coluna, desc)) = &consulta.ordenar {
                let i = tabela.indice(coluna)?;
                linhas.sort_by(|a, b| {
                    let ord = comparar(&a[i], &b[i]);
                    if *desc {
                        ord.reverse()
                    } else {
                        ord
                    }
                });
            }
            let indices = itens
                .iter()
                .map(|i| match i {
                    Item::Coluna(c) => tabela.indice(c),
                    Item::Agregado { .. } => unreachable!("sem agregados neste ramo"),
                })
                .collect::<Result<Vec<_>>>()?;
            let linhas = linhas
                .into_iter()
                .map(|l| indices.iter().map(|&i| l[i].clone()).collect())
                .collect();
            (itens.iter().map(Item::nome).collect(), linhas)
        };

        if tem_agregado || consulta.agrupar.is_some() {
            if let Some((nome, desc)) = &consulta.ordenar {
                let i = colunas
                    .iter()
                    .position(|c| c.eq_ignore_ascii_case(nome))
                    .ok_or_else(|| Erro::ColunaInexistente(nome.clone()))?;
                linhas.sort_by(|a, b| {
                    let ord = comparar(&a[i], &b[i]);
                    if *desc {
                        ord.reverse()
                    } else {
                        ord
                    }
                });
            }
        }

        if let Some(n) = consulta.limite {
            linhas.truncate(n);
        }
        Ok(Resultado { colunas, linhas })
    }
}

/// Agrupa as linhas (por `agrupar`, ou tudo em um grupo) e calcula os itens.
/// Colunas simples precisam estar em GROUP BY, como em SQL padrão.
fn agregar(
    tabela: &Tabela,
    itens: &[Item],
    agrupar: Option<&str>,
    linhas: Vec<&Vec<String>>,
) -> Result<(Vec<String>, Vec<Vec<String>>)> {
    let chave_idx = match agrupar {
        Some(c) => Some(tabela.indice(c)?),
        None => None,
    };
    for item in itens {
        if let Item::Coluna(c) = item {
            let igual_a_chave = agrupar.is_some_and(|g| g.eq_ignore_ascii_case(c));
            if !igual_a_chave {
                return Err(Erro::Sintaxe(format!(
                    "coluna '{c}' precisa aparecer em GROUP BY ou dentro de uma função"
                )));
            }
        }
    }

    // Grupos na ordem em que aparecem, com as linhas de cada um.
    let mut grupos: Vec<(String, Vec<&Vec<String>>)> = Vec::new();
    for l in linhas {
        let chave = chave_idx.map(|i| l[i].clone()).unwrap_or_default();
        match grupos.iter_mut().find(|(k, _)| *k == chave) {
            Some((_, v)) => v.push(l),
            None => grupos.push((chave, vec![l])),
        }
    }
    // Sem GROUP BY, sempre existe um grupo (mesmo vazio), como em SQL.
    if chave_idx.is_none() && grupos.is_empty() {
        grupos.push((String::new(), Vec::new()));
    }

    let colunas: Vec<String> = itens.iter().map(Item::nome).collect();
    let mut saida = Vec::new();
    for (_, membros) in &grupos {
        let mut linha = Vec::new();
        for item in itens {
            linha.push(match item {
                Item::Coluna(c) => {
                    let i = tabela.indice(c)?;
                    membros.first().map(|l| l[i].clone()).unwrap_or_default()
                }
                Item::Agregado { funcao, coluna } => {
                    let valores: Vec<&str> = match coluna {
                        Some(c) => {
                            let i = tabela.indice(c)?;
                            membros.iter().map(|l| l[i].as_str()).collect()
                        }
                        None => membros.iter().map(|_| "").collect(),
                    };
                    calcular(*funcao, coluna.is_none(), &valores)
                }
            });
        }
        saida.push(linha);
    }
    Ok((colunas, saida))
}

fn calcular(funcao: Agregado, eh_contagem_total: bool, valores: &[&str]) -> String {
    if funcao == Agregado::Contar {
        return if eh_contagem_total {
            valores.len().to_string()
        } else {
            valores.iter().filter(|v| !v.is_empty()).count().to_string()
        };
    }
    let numeros: Vec<f64> = valores
        .iter()
        .filter_map(|v| v.parse::<f64>().ok())
        .collect();
    if numeros.is_empty() {
        return String::new();
    }
    let formatar = |x: f64| {
        if x.fract() == 0.0 && x.abs() < 1e15 {
            format!("{}", x as i64)
        } else {
            format!("{x:.2}")
        }
    };
    match funcao {
        Agregado::Somar => formatar(numeros.iter().sum()),
        Agregado::Media => formatar(numeros.iter().sum::<f64>() / numeros.len() as f64),
        Agregado::Minimo => formatar(numeros.iter().cloned().fold(f64::INFINITY, f64::min)),
        Agregado::Maximo => formatar(numeros.iter().cloned().fold(f64::NEG_INFINITY, f64::max)),
        Agregado::Contar => unreachable!(),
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
                "id,nome,cidade,saldo\n1,Ana,Maués,150.5\n2,\"Silva, Bruno\",Manaus,20\n3,Carla,Maués,900\n4,Dani,Manaus,30\n",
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
        assert_eq!(r.linhas.len(), 4);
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
        let r = banco()
            .executar("SELECT nome FROM clientes WHERE saldo < 150")
            .unwrap();
        assert_eq!(r.linhas, vec![vec!["Silva, Bruno"], vec!["Dani"]]);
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
    fn count_sum_avg_min_max_sem_group() {
        let r = banco()
            .executar(
                "SELECT COUNT(*), SUM(saldo), AVG(saldo), MIN(saldo), MAX(saldo) FROM clientes",
            )
            .unwrap();
        assert_eq!(r.linhas, vec![vec!["4", "1100.50", "275.12", "20", "900"]]);
    }

    #[test]
    fn group_by_com_agregados() {
        let r = banco()
            .executar("SELECT cidade, COUNT(*), SUM(saldo) FROM clientes GROUP BY cidade ORDER BY SUM(saldo) DESC")
            .unwrap();
        assert_eq!(r.colunas, vec!["cidade", "COUNT(*)", "SUM(saldo)"]);
        assert_eq!(r.linhas[0], vec!["Maués", "2", "1050.50"]);
        assert_eq!(r.linhas[1], vec!["Manaus", "2", "50"]);
    }

    #[test]
    fn agregado_com_where_filtra_antes() {
        let r = banco()
            .executar("SELECT COUNT(*) FROM clientes WHERE cidade = 'Manaus'")
            .unwrap();
        assert_eq!(r.linhas, vec![vec!["2"]]);
    }

    #[test]
    fn coluna_fora_do_group_by_e_erro() {
        assert!(matches!(
            banco().executar("SELECT nome, COUNT(*) FROM clientes GROUP BY cidade"),
            Err(Erro::Sintaxe(_))
        ));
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
        assert!(matches!(
            banco().executar("SELEC * FROM clientes"),
            Err(Erro::Sintaxe(_))
        ));
        assert!(matches!(
            banco().executar("SELECT SUM(*) FROM clientes"),
            Err(Erro::Sintaxe(_))
        ));
        assert!(matches!(
            banco().executar("SELECT FOO(saldo) FROM clientes"),
            Err(Erro::Sintaxe(_))
        ));
    }
}
