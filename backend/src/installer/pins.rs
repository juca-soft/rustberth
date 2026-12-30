//! Programas baixados pelo setup: versão, origem oficial e soma SHA-256 fixadas em cada release do
//! RustBerth. Node.js, pnpm, Go e Rust ficam em `toolchains`.
//!
//! Para subir uma versão, troque os três campos juntos. A soma vem do próprio projeto: campo
//! `digest` da release no GitHub, `sha256_sum` na API do python.org ou o SHA256SUMS do Ubuntu.

pub struct Pin {
    pub name: &'static str,
    pub version: &'static str,
    pub url: &'static str,
    pub sha256: &'static str,
}

#[cfg(windows)]
pub const GIT: Pin = Pin {
    name: "Git",
    version: "2.56.1.2",
    url: "https://github.com/git-for-windows/git/releases/download/v2.56.1.windows.2/Git-2.56.1.2-64-bit.exe",
    sha256: "4666c08263a3d9e2b2631cc27a4b4b4fac67ce9815470b8fe10219dc09bd8b1f",
};

/// A última 3.13 com instalador para Windows: depois dela a linha só recebe código-fonte.
#[cfg(windows)]
pub const PYTHON: Pin = Pin {
    name: "Python",
    version: "3.13.17",
    url: "https://www.python.org/ftp/python/3.13.17/python-3.13.17-amd64.exe",
    sha256: "5da012101ba2e17113a9a1cd901e9ce1441086f2b7ecb5de06ec94163899a190",
};

/// O WSL direto da Microsoft no GitHub, sem passar pela Store.
#[cfg(windows)]
pub const WSL: Pin = Pin {
    name: "WSL",
    version: "3.0.5",
    url: "https://github.com/microsoft/WSL/releases/download/3.0.5/wsl.3.0.5.0.x64.msi",
    sha256: "2313efc5873e3f8552f42e77f950fabd913c0289078fa89d2100f3421a525eaa",
};

#[cfg(windows)]
pub const UBUNTU: Pin = Pin {
    name: "Ubuntu para WSL",
    version: "24.04.5",
    url: "https://releases.ubuntu.com/24.04/ubuntu-24.04.5-wsl-amd64.wsl",
    sha256: "bb415d824822c4b878125729af451a5d18fb13d1cf5cbed9a7393ad64ac6039e",
};

#[cfg(windows)]
pub const CLOUDFLARED: Pin = Pin {
    name: "cloudflared",
    version: "2026.12.2",
    url: "https://github.com/cloudflare/cloudflared/releases/download/2026.12.2/cloudflared-windows-amd64.msi",
    sha256: "361a52be552dac28f4c65f8b0cc2e7a83080940ff9a7c7099e4067b16542e410",
};

#[cfg(all(unix, target_arch = "aarch64"))]
pub const CLOUDFLARED: Pin = Pin {
    name: "cloudflared",
    version: "2026.12.2",
    url: "https://github.com/cloudflare/cloudflared/releases/download/2026.12.2/cloudflared-linux-arm64.deb",
    sha256: "4965447dd47f3a30d3a98cc6b2f17e3bdacf2576d7a987a934b38986397caa33",
};

#[cfg(all(unix, not(target_arch = "aarch64")))]
pub const CLOUDFLARED: Pin = Pin {
    name: "cloudflared",
    version: "2026.12.2",
    url: "https://github.com/cloudflare/cloudflared/releases/download/2026.12.2/cloudflared-linux-amd64.deb",
    sha256: "a260a36f2ca67f64f71c8cdfda0e1c7a5c8bc32c6da0bb186f4a3e4481a11ac9",
};
