use inslag_asset_pipeline::{Result, invalid};
use std::{
    collections::VecDeque,
    io::{self, BufRead, BufReader, Write},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
};

pub(super) struct Worker {
    child: Child,
    input: Option<ChildStdin>,
    output: BufReader<ChildStdout>,
    completed: usize,
}

impl Worker {
    pub(super) fn start() -> Result<Self> {
        let executable = std::env::var_os("BLENDER").unwrap_or_else(|| "blender".into());
        let mut command = Command::new(executable);
        command.args([
            "--background",
            "--factory-startup",
            "--disable-autoexec",
            "--python-exit-code",
            "1",
            "--python-expr",
            include_str!("render.py"),
        ]);
        let worker = Self::spawn(command).map_err(|error| {
            invalid(format!(
                "cannot start Blender: {error}; set BLENDER to the pinned executable"
            ))
        })?;
        eprintln!("assets: started Blender");
        Ok(worker)
    }

    fn spawn(mut command: Command) -> io::Result<Self> {
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        Ok(Self {
            input: child.stdin.take(),
            output: BufReader::new(child.stdout.take().expect("piped stdout")),
            child,
            completed: 0,
        })
    }

    pub(super) fn render(&mut self, job: &serde_json::Value) -> Result<()> {
        let input = self.input.as_mut().expect("piped stdin");
        let mut request = serde_json::to_vec(job)?;
        request.push(b'\n');
        input.write_all(&request)?;
        let mut recent = VecDeque::new();
        let mut line = Vec::new();
        loop {
            line.clear();
            if self.output.read_until(b'\n', &mut line)? == 0 {
                let status = self.child.wait()?;
                return Err(invalid(format!(
                    "Blender exited before finishing the render ({status})\n{}",
                    recent.into_iter().collect::<String>()
                )));
            }
            if line == b"INSLAG_RENDER_DONE\n" || line == b"INSLAG_RENDER_DONE\r\n" {
                self.completed += 1;
                if self.completed.is_multiple_of(25) {
                    eprintln!("assets: Blender finished {} jobs", self.completed);
                }
                return Ok(());
            }
            if recent.len() == 12 {
                recent.pop_front();
            }
            recent.push_back(String::from_utf8_lossy(&line).into_owned());
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn one_worker_accepts_multiple_jobs_and_exits_on_drop() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let completed = directory.path().join("completed");
        let mut command = Command::new("sh");
        command
            .args([
                "-c",
                r#"
                while IFS= read -r job; do
                    echo "rendering $job"
                    echo INSLAG_RENDER_DONE
                done
                echo done > "$1"
                "#,
                "worker",
            ])
            .arg(&completed);
        let mut worker = Worker::spawn(command)?;
        worker.render(&serde_json::json!({"frame": 1}))?;
        worker.render(&serde_json::json!({"frame": 2}))?;
        assert!(!completed.exists());
        drop(worker);
        assert_eq!(std::fs::read_to_string(completed)?, "done\n");
        Ok(())
    }

    #[test]
    fn worker_failure_reports_the_last_render_output() -> Result<()> {
        let mut command = Command::new("sh");
        command.args(["-c", "read job; echo bad-layer; exit 1"]);
        let error = Worker::spawn(command)?
            .render(&serde_json::json!({}))
            .unwrap_err();
        assert!(error.to_string().contains("bad-layer"));
        Ok(())
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.input.take();
        let _ = io::copy(&mut self.output, &mut io::sink());
        let _ = self.child.wait();
    }
}
