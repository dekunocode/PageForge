use std::collections::BTreeSet;
use std::fmt;

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PageRangeError {
    InvalidPageCount,
    Empty,
    InvalidSyntax(String),
    OutOfRange { page_count: usize },
}

impl fmt::Display for PageRangeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidPageCount => write!(f, "ページ数が不正です。"),
            Self::Empty => write!(f, "抽出するページを指定してください。"),
            Self::InvalidSyntax(part) => write!(f, "ページ範囲「{part}」を解釈できません。"),
            Self::OutOfRange { page_count } => {
                write!(f, "ページ範囲は1～{page_count}で指定してください。")
            }
        }
    }
}

impl std::error::Error for PageRangeError {}

/// "1,3-5" のような 1 始まりの範囲表記を 0 始まりのソート済みインデックス列へ変換する。
#[allow(dead_code)]
pub fn parse_page_range(text: &str, page_count: usize) -> Result<Vec<usize>, PageRangeError> {
    if page_count == 0 {
        return Err(PageRangeError::InvalidPageCount);
    }

    let mut pages = BTreeSet::new();
    for raw_part in text.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        if raw_part.contains('-') {
            let bounds: Vec<&str> = raw_part.split('-').map(str::trim).collect();
            if bounds.len() != 2 {
                return Err(PageRangeError::InvalidSyntax(raw_part.to_string()));
            }
            let start = bounds[0]
                .parse::<usize>()
                .map_err(|_| PageRangeError::InvalidSyntax(raw_part.to_string()))?;
            let end = bounds[1]
                .parse::<usize>()
                .map_err(|_| PageRangeError::InvalidSyntax(raw_part.to_string()))?;

            if start < 1 || end > page_count || start > end {
                return Err(PageRangeError::OutOfRange { page_count });
            }

            for page in start..=end {
                pages.insert(page - 1);
            }
        } else {
            let page = raw_part
                .parse::<usize>()
                .map_err(|_| PageRangeError::OutOfRange { page_count })?;
            if page < 1 || page > page_count {
                return Err(PageRangeError::OutOfRange { page_count });
            }
            pages.insert(page - 1);
        }
    }

    if pages.is_empty() {
        return Err(PageRangeError::Empty);
    }

    Ok(pages.into_iter().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_single_and_ranges() {
        assert_eq!(parse_page_range("1, 3-5, 2", 6).unwrap(), vec![0, 1, 2, 3, 4]);
    }

    #[test]
    fn rejects_out_of_range() {
        assert!(matches!(
            parse_page_range("0", 5),
            Err(PageRangeError::OutOfRange { page_count: 5 })
        ));
        assert!(matches!(
            parse_page_range("2-6", 5),
            Err(PageRangeError::OutOfRange { page_count: 5 })
        ));
        assert!(matches!(
            parse_page_range("4-2", 5),
            Err(PageRangeError::OutOfRange { page_count: 5 })
        ));
    }

    #[test]
    fn rejects_empty_or_invalid() {
        assert_eq!(parse_page_range("  , ", 3), Err(PageRangeError::Empty));
        assert!(matches!(
            parse_page_range("1-2-3", 5),
            Err(PageRangeError::InvalidSyntax(_))
        ));
    }
}
