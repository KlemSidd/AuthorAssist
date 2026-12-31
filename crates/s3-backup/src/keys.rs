use crate::error::{Error, Result};

pub fn sanitize_prefix(prefix: &str) -> Result<String> {
    let p = prefix.trim().trim_matches('/');
    if p.contains("..") || p.contains('\\') || p.contains('\0') {
        return Err(Error::InvalidPrefix);
    }
    Ok(p.to_string())
}

pub fn join_key(prefix: &str, rest: &str) -> String {
    let rest = rest.trim_start_matches('/');
    if prefix.is_empty() {
        rest.to_string()
    } else {
        format!("{prefix}/{rest}")
    }
}

pub fn lease_key(prefix: &str) -> String {
    join_key(prefix, "lease.json")
}

pub fn latest_key(prefix: &str) -> String {
    join_key(prefix, "latest.json")
}

pub fn snapshot_zip_key(prefix: &str, id: &str) -> String {
    join_key(prefix, &format!("snapshots/{id}/snapshot.zip"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefix_rejects_dotdot() {
        assert!(sanitize_prefix("../etc").is_err());
        assert_eq!(sanitize_prefix("/aa/uni/").unwrap(), "aa/uni");
        assert_eq!(join_key("aa", "lease.json"), "aa/lease.json");
        assert_eq!(join_key("", "lease.json"), "lease.json");
    }
}
