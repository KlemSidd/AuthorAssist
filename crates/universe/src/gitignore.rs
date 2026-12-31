//! Default universe `.gitignore`. Written on create. Includes `.pi/` and `models.json`.

pub const GITIGNORE: &str = "\
# project locks, backups, rebuildable indexes
**/nwProject.lock
**/nwProject.bak
books/*/meta/
books/*/cache/
*.bak

# leftover agent config — never load, never commit
.pi/
models.json

# AuthorAssist rebuildable caches and harness scratch
.authorassist/
**/*.sqlite
**/*.sqlite-wal
**/*.sqlite-shm

# Chats: keep research sessions; drop scratch and huge raw dumps
chats/scratch/
chats/imported/raw/

# OS junk
.DS_Store
Thumbs.db
desktop.ini
*~
*.swp

# Secrets — never commit, even if misplaced
auth.json
**/.env
**/.env.*
*.pem
id_rsa
id_ed25519
";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ignores_pi_and_models_and_authorassist() {
        assert!(GITIGNORE.contains(".pi/\n"));
        assert!(GITIGNORE.contains("models.json\n"));
        assert!(GITIGNORE.contains(".authorassist/\n"));
        assert!(GITIGNORE.contains("auth.json\n"));
        assert!(GITIGNORE.contains("books/*/meta/\n"));
        assert!(GITIGNORE.contains("books/*/cache/\n"));
        assert!(!GITIGNORE.contains("**/meta/\n"));
        assert!(!GITIGNORE.contains("**/cache/\n"));
        assert!(!GITIGNORE.contains("lease.json"));
        assert!(!GITIGNORE.contains("publish/"));
        assert!(!GITIGNORE.contains("*.key\n"));
        assert!(GITIGNORE.ends_with('\n'));
    }
}
