import json
import pathlib
import subprocess
import sys

revision = sys.argv[1]
old = "9deba0294b9bc132c114cb19aa4dd32e7b739f93"
if revision != old:
    for name in ("Cargo.toml", "Cargo.lock"):
        path = pathlib.Path(name)
        path.write_text(path.read_text().replace(old, revision))

metadata = json.loads(subprocess.check_output(["cargo", "metadata", "--locked", "--format-version", "1"]))
graph = next(p for p in metadata["packages"] if p["name"] == "logseq-graph")
path = pathlib.Path(graph["manifest_path"]).parent / "src/engine/write/commit.rs"
source = subprocess.check_output(
    ["git", "show", "HEAD:crates/graph/src/engine/write/commit.rs"], cwd=path.parent, text=True
)
hooks = {
    "        self.source\n            .write_text_checked(file.path(), &source, base_fingerprint)?;": """
        if file.name() == "Personal" {
            eprintln!("TRACE candidate {:?}: {:?}", std::time::SystemTime::now(), source);
        }
        self.source
            .write_text_checked(file.path(), &source, base_fingerprint)?;
        if file.name() == "Personal" {
            eprintln!("TRACE committed {:?}: {:?}", std::time::SystemTime::now(), source);
            if let Some(rewrite) = std::env::var_os("TRACE_REPLAY_PERSONAL") {
                let temp = file.path().with_extension("trace-replay");
                std::fs::write(&temp, rewrite.to_str().unwrap()).unwrap();
                std::fs::rename(temp, file.path()).unwrap();
                eprintln!("TRACE replay external save {:?}: {:?}", std::time::SystemTime::now(), rewrite);
            }
        }""",
    "        let fresh_text = reread_after_write(&fresh)?;": """
        let fresh_text = reread_after_write(&fresh)?;
        if file.name() == "Personal" {
            eprintln!("TRACE reread {:?}: {:?}", std::time::SystemTime::now(), fresh_text);
        }""",
    "                Ok(view_of(located))\n            }\n            AnswerAddress::Path(address)": """
                if page == "Personal" {
                    eprintln!("TRACE projected preorder={preorder} row={located:?}");
                }
                Ok(view_of(located))
            }
            AnswerAddress::Path(address)""",
}
for before, after in hooks.items():
    assert source.count(before) == 1, before
    source = source.replace(before, after.strip("\n"))
path.write_text(source)
