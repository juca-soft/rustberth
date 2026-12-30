#!/bin/sh
# Instala a última versão do RustBerth no Debian ou no Ubuntu.
#   curl -fsSL https://raw.githubusercontent.com/juca-soft/rustberth/main/scripts/install.sh | sudo sh
#
# Baixa o .deb da última release, confere a soma SHA-256 e instala com o apt.
set -eu

REPO="${RUSTBERTH_REPO:-juca-soft/rustberth}"

fail() {
    echo "✗ $1" >&2
    exit 1
}

# numa função: se o download deste script cair no meio, nada é executado
main() {
    [ "$(id -u)" = 0 ] || fail "rode com sudo"
    command -v apt-get >/dev/null || fail "este instalador cobre Debian e Ubuntu (apt)"
    command -v curl >/dev/null || fail "instale o curl: sudo apt install curl"

    case "$(dpkg --print-architecture)" in
        amd64) arch=amd64 ;;
        arm64) arch=arm64 ;;
        *) fail "não há pacote para $(dpkg --print-architecture), só amd64 e arm64" ;;
    esac

    echo "▸ Procurando a última versão"
    # .../releases/latest redireciona para .../releases/tag/vX.Y.Z
    url=$(curl -fsSLI -o /dev/null -w '%{url_effective}' "https://github.com/$REPO/releases/latest") ||
        fail "não encontrei nenhuma versão publicada em github.com/$REPO"
    version=${url##*/v}
    case "$version" in
        [0-9]*.[0-9]*.[0-9]*) ;;
        *) fail "ainda não há nenhuma versão publicada em github.com/$REPO" ;;
    esac

    dir=$(mktemp -d)
    trap 'rm -rf "$dir"' EXIT
    # o apt lê o arquivo com o usuário _apt
    chmod 755 "$dir"
    deb="rustberth_${version}_${arch}.deb"
    base="https://github.com/$REPO/releases/download/v$version"

    echo "▸ Baixando o RustBerth $version ($arch)"
    curl -fsSL --proto '=https' -o "$dir/$deb" "$base/$deb" || fail "não consegui baixar $deb"
    curl -fsSL --proto '=https' -o "$dir/SHA256SUMS" "$base/SHA256SUMS" || fail "não consegui baixar as somas"
    (cd "$dir" && grep -F " $deb" SHA256SUMS | sha256sum -c --quiet -) || fail "o arquivo baixado não confere com a soma SHA-256"

    echo "▸ Instalando"
    apt-get update -qq || true
    apt-get install -y "$dir/$deb"
}

main "$@"
