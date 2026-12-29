"""Resolve once per release lane and provision only the resulting locked inputs."""

from __future__ import annotations

import hashlib
import json
import os
import re
import shutil
import subprocess
import tarfile
import tomllib
import zipfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
TOOLS = json.loads((HERE / "release_tools.json").read_text())
LANES = ("linux", "macos", "windows")
STORED_LOCKS = {"npm": "npm-tools.lock", "pypi": "pypi-wheels.lock"}


def require(ok, reason):
    """Raise even when Python runs with optimizations enabled."""
    if not ok:
        raise ValueError(reason)


def digest(path):
    """Hash a file without loading a toolchain into memory."""
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def executable(argv, env):
    """Resolve from the isolated PATH explicitly, including on Windows."""
    if env is None or os.path.isabs(argv[0]):
        return argv
    path = shutil.which(argv[0], path=env["PATH"])
    require(path, f"Missing required executable {argv[0]}")
    return [path, *argv[1:]]


def setup_hint(log):
    """Expose only allowlisted failure categories in CI. Keep the tool's log private."""
    for marker, reason in (
        ("curl/curl.h", "libcurl headers"),
        ("expat.h", "Expat headers"),
        ("zlib.h", "zlib headers"),
        ("openssl/", "OpenSSL headers"),
        ("No space left on device", "insufficient disk space"),
        ("No such file or directory", "missing build input"),
        ("error: failed to", "Cargo build failure"),
        ("Permission denied", "permission error"),
        ("Could not resolve host", "DNS resolution failed"),
        ("The requested URL returned error: 404", "artifact not found"),
        ("The requested URL returned error: 403", "download denied"),
        ("The requested URL returned error: 429", "rate limited"),
        ("No solution found", "dependency resolution failed"),
    ):
        if marker in log:
            return reason
    return "see private setup-failure.log"


def run(argv, cwd, env=None, timeout=600):
    """Check setup commands, retaining their errors on failure."""
    p = subprocess.run(
        executable(argv, env),
        cwd=cwd,
        env=env,
        capture_output=True,
        timeout=timeout,
        text=True,
        check=False,
    )
    if p.returncode:
        (cwd / "setup-failure.log").write_text(p.stdout + p.stderr, encoding="utf-8")
        raise ValueError(
            f"{Path(argv[0]).name} exited {p.returncode} ({setup_hint(p.stderr + p.stdout)})"
        )
    return p.stdout or p.stderr


def fetch(url, dest):
    """Restrict source and redirects to HTTPS and reject HTTP error pages."""
    run(
        [
            "curl",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "-fsSL",
            "--retry",
            "3",
            "--max-time",
            "300",
            "--output",
            str(dest),
            url,
        ],
        dest.parent,
    )


def semver(s):
    """Accept numeric release versions only, never prereleases or moving labels."""
    require(
        isinstance(s, str) and re.fullmatch(r"\d+\.\d+(?:\.\d+)?", s),
        f"Invalid stable version {s!r}",
    )
    return tuple(map(int, s.split(".")))


def resolve_one(tool, text, lane):
    """Interpret one official response. Ambiguous assets fail closed."""
    kind = tool["kind"]
    info = {}
    if kind == "rust":
        pkg = tomllib.loads(text)["pkg"]
        v = pkg["rust"]["version"].split()[0]
        info["components"] = {
            name: pkg[name]["target"]["x86_64-unknown-linux-gnu"]["xz_hash"]
            for name in (
                "cargo",
                "rustc",
                "rust-std",
                "clippy-preview",
                "rustfmt-preview",
            )
        }
        info["url"] = tool["source"].replace("stable", v)
    elif kind == "index":
        v = max(re.findall(tool["match"], text), key=semver)
    elif kind == "text":
        v = text.strip().removeprefix("v")
    elif kind == "apple":
        v, info["build"] = max(
            re.findall(tool["match"], text),
            key=lambda x: semver(x[0] + ".0" if "." not in x[0] else x[0]),
        )
    else:
        data = json.loads(text)
        if kind == "gradle":
            require(
                data["current"] and data["released"] and not data["snapshot"]
                and not data["broken"] and not data["rcFor"],
                "Unstable Gradle",
            )
            v = data["version"]
            info.update(url=data["downloadUrl"], sha256=data["checksum"])
        elif kind == "temurin":
            require(not data["prerelease"] and not data["draft"], "Unstable JDK")
            (asset,) = [
                a for a in data["assets"]
                if re.fullmatch(r"OpenJDK21U-jdk_x64_linux_hotspot_.*\.tar\.gz", a["name"])
            ]
            tag = re.fullmatch(r"jdk-(21\.\d+\.\d+(?:\.\d+)?)\+\d+", data["tag_name"])
            require(tag is not None, "Invalid Temurin 21 release")
            v = tag[1]
            info["url"] = asset["browser_download_url"]
            if asset.get("digest"):
                info["sha256"] = asset["digest"].removeprefix("sha256:")
        elif kind == "github":
            require(
                not data["prerelease"] and not data["draft"], "Not a stable release"
            )
            v = data["tag_name"].removeprefix("cargo-nextest-").removeprefix("v")
            (asset,) = [
                a for a in data["assets"] if a["name"] == tool["asset"].format(v=v)
            ]
            info["url"] = asset["browser_download_url"]
            if asset.get("digest"):
                info["sha256"] = asset["digest"].removeprefix("sha256:")
        elif kind == "go":
            releases = [d for d in data if d["stable"]]
            release = max(releases, key=lambda d: semver(d["version"][2:]))
            v = release["version"][2:]
            (dist,) = [
                f
                for f in release["files"]
                if f["os"] == lane and f["arch"] == "amd64" and f["kind"] == "archive"
            ]
            info.update(
                url="https://go.dev/dl/" + dist["filename"], sha256=dist["sha256"]
            )
        elif kind == "node":
            v = max(
                (
                    d["version"][1:]
                    for d in data
                    if "linux-x64" in d["files"]
                    and re.fullmatch(r"v\d+\.\d+\.\d+", d["version"])
                ),
                key=semver,
            )
        elif kind == "swift":
            v = max(
                (d["name"] for d in data if d.get("tag", "").endswith("-RELEASE")),
                key=semver,
            )
        elif kind == "npm":
            v = data["version"]
            info.update(
                integrity=data["dist"]["integrity"], url=data["dist"]["tarball"]
            )
        elif kind == "pypi":
            v = data["info"]["version"]
            info["url"] = tool["source"].replace("/json", f"/{v}/json")
        elif kind == "hashicorp":
            v = data["current_version"]
        else:
            raise ValueError(kind)
    if kind != "temurin":  # JDK patch releases can have four numeric components.
        semver(v + ".0" if kind == "apple" and "." not in v else v)
    if "url" in tool:
        info["url"] = tool["url"].format(v=v)
    return dict(version=v, source=tool["source"], **info)


def resolve(lane, dest):
    """Resolve every required release before running tests, in registry order."""
    dest.mkdir(parents=True)
    locked = {}
    for name, tool in TOOLS.items():
        if lane not in tool["lanes"]:
            continue
        if tool["kind"] == "bundled":
            continue
        path = dest / name
        print("Resolving", name, flush=True)
        fetch(tool["source"], path)
        locked[name] = resolve_one(tool, path.read_text(), lane)
    for name, tool in TOOLS.items():
        if lane in tool["lanes"] and tool["kind"] == "bundled":
            locked[name] = locked[tool["distribution"]]
    return locked


def check_latest(locked, current):
    """Reject stale versions, changed URLs, missing entries and changed publisher hashes."""
    require(locked.keys() == current.keys(), "Tool inventory changed")
    for name, row in current.items():
        require(
            all(locked[name].get(k) == v for k, v in row.items()),
            f"Upstream drift for {name}. Prepare a new baseline.",
        )


def select_npm(root, locked):
    """Select each package's own declared CLI even when another package exports the same name."""
    selected = root / "selected"
    selected.mkdir()
    for name in locked:
        spec = TOOLS[name]
        if spec["kind"] != "npm":
            continue
        package = root / "node_modules" / spec["package"]
        meta = json.loads((package / "package.json").read_text(encoding="utf-8"))
        require(
            meta["name"] == spec["package"]
            and meta["version"] == locked[name]["version"],
            name,
        )
        bins = meta["bin"]
        target = (package / (bins if isinstance(bins, str) else bins[name])).resolve(
            strict=True
        )
        require(target.is_relative_to(package.resolve()), "Invalid CLI path")
        target.chmod(target.stat().st_mode | 0o111)
        (selected / name).symlink_to(target)
    return selected


def package_env(root, env, locked, system, fresh):
    """Capture transitive locks once. Reinstalls always use npm ci or hashed uv sync."""
    packages = {
        TOOLS[k]["package"]: d["version"]
        for k, d in locked.items()
        if TOOLS[k]["kind"] == system
    }
    if not packages:
        return
    stored = root.parent / "locks" / STORED_LOCKS[system]
    root.mkdir()
    if system == "npm":
        manifest = {
            "name": "shk-checks",
            "version": "1.0.0",
            "private": True,
            "dependencies": packages,
        }
        (root / "package.json").write_text(json.dumps(manifest))
        lock = root / "package-lock.json"
        opts = ["--no-audit", "--no-fund", "--ignore-scripts"]
        if fresh:
            run(["npm", "install", "--package-lock-only", *opts], root, env)
        else:
            shutil.copyfile(stored, lock)
        npm_lock = json.loads(lock.read_text())
        data = npm_lock["packages"]
        for pkg in data.values():
            pkg.pop("funding", None)
            if "resolved" in pkg:
                require(
                    pkg["resolved"].startswith("https://registry.npmjs.org/")
                    and pkg.get("integrity"),
                    "Non-registry package",
                )
        if fresh:
            lock.write_text(
                json.dumps(npm_lock, sort_keys=True, indent=2) + "\n",
                encoding="utf-8",
                newline="\n",
            )
        for k, d in locked.items():
            if TOOLS[k]["kind"] == "npm":
                npm = data["node_modules/" + TOOLS[k]["package"]]
                require(
                    npm["version"] == d["version"]
                    and npm["integrity"] == d["integrity"],
                    k,
                )
        run(["npm", "ci", *opts], root, env)
        prepend(env, select_npm(root, locked))
    else:
        lock = root / "requirements.txt"
        (root / "requirements.in").write_text(
            "".join(f"{p}=={v}\n" for p, v in sorted(packages.items()))
        )
        run(["uv", "venv", "--python", "3.13.11", ".venv"], root, env)
        py = str(root / ".venv/bin/python")
        if fresh:
            run(
                [
                    "uv",
                    "pip",
                    "compile",
                    "--python",
                    py,
                    "--generate-hashes",
                    "--no-header",
                    "--only-binary",
                    ":all:",
                    "requirements.in",
                    "-o",
                    lock.name,
                ],
                root,
                env,
            )
        else:
            shutil.copyfile(stored, lock)
        run(
            [
                "uv",
                "pip",
                "sync",
                "--python",
                py,
                "--require-hashes",
                "--only-binary",
                ":all:",
                lock.name,
            ],
            root,
            env,
        )
        prepend(env, root / ".venv/bin")
    if fresh:
        shutil.copyfile(lock, stored)


def prepend(env, path):
    """Prefer isolated executables to any runner-provided versions."""
    env["PATH"] = str(path) + os.pathsep + env["PATH"]


def archive(root, env, name, row, fresh):
    """Validate an upstream or reviewed checksum before extracting a distribution."""
    url = row["url"]
    target = root / name
    target.mkdir()
    src = target / "download"
    fetch(url, src)
    sha = digest(src)
    if fresh and "sha256" not in row:
        row["sha256"] = sha
    require(sha == row["sha256"], f"Checksum mismatch: {name}")
    if url.endswith(".zip"):
        with zipfile.ZipFile(src) as z:
            z.extractall(target)
    elif url.endswith((".tar.xz", ".tar.gz", ".tgz")):
        with tarfile.open(src) as t:
            t.extractall(target, filter="data")
    else:
        src.rename(target / name)
    if name == "gradle":
        env["GRADLE_USER_HOME"] = str(root / "home" / ".gradle")
    if name in ("go", "node", "java", "mvn", "ctest"):
        (folder,) = [x for x in target.iterdir() if x.is_dir()]
        if name == "ctest":
            require((folder / "bin" / "ctest").is_file(), "Missing bin/ctest")
        prepend(env, folder / "bin")
        if name == "java":
            env["JAVA_HOME"] = str(folder)
            env["MAVEN_OPTS"] = "-Duser.home=" + env["HOME"]
    elif TOOLS[name].get("build") == "git":
        (folder,) = [x for x in target.iterdir() if x.is_dir()]
        run(
            [
                "make",
                "-j2",
                "NO_TCLTK=YesPlease",
                "NO_GETTEXT=YesPlease",
                "prefix=" + str(target),
                "install",
            ],
            folder,
            env,
        )
        prepend(env, target / "bin")
    else:
        (exe,) = [p for p in target.rglob(name) if p.is_file()]
        exe.chmod(0o755)
        if TOOLS[name].get("plugin"):
            plugins = Path(env["DOCKER_CONFIG"]) / "cli-plugins"
            plugins.mkdir(parents=True, exist_ok=True)
            shutil.copy2(exe, plugins / name)
        else:
            prepend(env, exe.parent)


def provision(root, locked, fresh):
    """Install isolated executables and verify that the resolved tools really run."""
    root.mkdir(parents=True, exist_ok=True)
    env = {
        k: v
        for k, v in os.environ.items()
        if k
        in (
            "PATH",
            "SystemRoot",
            "SYSTEMROOT",
            "WINDIR",
            "PATHEXT",
            "COMSPEC",
            "TEMP",
            "TMP",
            "TMPDIR",
            "USERPROFILE",
            "LOCALAPPDATA",
            "APPDATA",
            "UV_PYTHON_INSTALL_DIR",
            "RUNNER_TEMP",
            "PROCESSOR_ARCHITECTURE",
        )
    }
    home = root / "home"
    home.mkdir()
    env.update(
        HOME=str(home),
        DOCKER_CONFIG=str(home / ".docker"),
        GOENV="off",
        GOTOOLCHAIN="local",
        GOTELEMETRY="off",
        NO_COLOR="1",
        CI="true",
        TZ="UTC",
        LANG="en_US.UTF-8" if "xcodebuild" in locked else "C.UTF-8",
        LC_ALL="en_US.UTF-8" if "xcodebuild" in locked else "C.UTF-8",
        PYTHONUTF8="1",
        SOURCE_DATE_EPOCH="1735689600",
        PYTHONHASHSEED="0",
        CHECKPOINT_DISABLE="1",
        GIT_CONFIG_NOSYSTEM="1",
        GIT_TERMINAL_PROMPT="0",
    )
    for name, row in locked.items():
        spec = TOOLS[name]
        kind = spec["kind"]
        print("Provisioning", name, row["version"], flush=True)
        if kind == "rust":
            manifest = root / "rust.toml"
            fetch(row["url"], manifest)
            require(
                resolve_one(spec, manifest.read_text(), "linux") == row,
                "Rust component drift",
            )
            env.update(
                RUSTUP_TOOLCHAIN=row["version"],
                RUSTUP_HOME=str(root / "rustup"),
                CARGO_HOME=str(root / "cargo-home"),
            )
            run(
                [
                    "rustup",
                    "toolchain",
                    "install",
                    row["version"],
                    "--profile",
                    "minimal",
                    "--component",
                    ",".join(spec["components"]),
                    "--no-self-update",
                ],
                root,
                env,
            )
        elif kind == "apple":
            options = sorted(Path("/Applications").glob("Xcode*.app"))
            for app in options:
                env["DEVELOPER_DIR"] = str(app / "Contents/Developer")
                p = subprocess.run(
                    spec["version"],
                    env=env,
                    capture_output=True,
                    text=True,
                    timeout=60,
                    check=False,
                )
                if p.returncode == 0 and p.stdout.strip().endswith(
                    "Build version " + row["build"]
                ):
                    break
            else:
                raise ValueError(f"Runner requires licensed Xcode build {row['build']}")
        elif kind not in ("swift", "npm", "pypi", "bundled"):
            archive(root, env, name, row, fresh)
    for system in ("npm", "pypi"):
        package_env(root / system, env, locked, system, fresh)
    versions = {}
    for name, row in locked.items():
        spec = TOOLS[name]
        if spec["kind"] == "bundled":
            parent = spec["distribution"]
            require(row == locked[parent], f"Mismatched {parent} distribution")
            (folder,) = [x for x in (root / parent).iterdir() if x.is_dir()]
            require((folder / "bin" / name).is_file(), f"Missing bin/{name}")
        output = run(spec["version"], root, env)
        expected = row["version"]
        if name == "ansible-playbook":
            output += run(
                [
                    "uv",
                    "pip",
                    "show",
                    "--python",
                    str(root / "pypi/.venv/bin/python"),
                    "ansible",
                ],
                root,
                env,
            ).split("Location:")[0]
        require(
            re.search(r"(?<![\d.])" + re.escape(expected) + r"(?![\d.])", output),
            f"{name} version mismatch (expected {expected})",
        )
        versions[name] = output
        for probe in spec.get("probe", []):
            versions[" ".join(probe)] = run(probe, root, env)
    return env, versions
