# Container image

The Linux `amd64` image includes the native C++ stream filter, the Rust profile and sample commands, synthesizable RTL, and the public source tree. Use Bash on Linux or under WSL on Windows for the binary examples below.

## Pull or build

```sh
image=ghcr.io/roonil03/fpgaboundarymessage:latest
docker pull "$image"
```

The `latest` tag follows tested builds from `main`. Use `ghcr.io/roonil03/fpgaboundarymessage:sha-<full-commit>` to pull a specific published commit. The workflow summary also provides a `docker pull` command pinned to the image digest. Public packages support anonymous pulls. For a private package, log in to `ghcr.io` with an account that has read access. [GitHub Container registry](https://docs.github.com/en/packages/working-with-a-github-packages-registry/working-with-the-container-registry)

To build from the repository root instead, run these commands and use the same examples below.

```sh
image=boundary-gate:local
docker build -t "$image" .
```

## Filter a binary stream

The default entry point is `gate-filter`. Send one session per container through standard input. Each input record has a four-byte big-endian length followed by the complete SOFH frame. Standard output is the concatenation of admitted order and cancel frames. Use `-i` to keep standard input open and omit the TTY so the stream remains binary. See [Native filter](native.md) for the stream contract and failure behavior.

```sh
offline=(docker run --rm --network none --read-only --cap-drop ALL
  --security-opt no-new-privileges --tmpfs /tmp:rw,exec,nosuid,nodev,size=128m,mode=1777)

set -o pipefail
"${offline[@]}" --entrypoint boundary-gate "$image" sample \
  | "${offline[@]}" -i "$image" > accepted.bin
wc -c < accepted.bin
```

The sample sends a signed setup, one order and one cancel from the bundled synthetic profile. The two admitted SOFH frames total 67 bytes.

## Generate a profile offline

The image runs as UID and GID `10001`. With the `offline` Bash array above, use the read-only source tree to verify the bundled profile or write generated headers under the writable temporary directory.

```sh
"${offline[@]}" --entrypoint boundary-gate "$image" generate --check
"${offline[@]}" --entrypoint boundary-gate "$image" generate --out-dir /tmp/generated
```

See the [public frame contract](../text-context.md) for creating independent verification cases.

## Publishing

The Container image workflow builds and tests the image on pull requests. A push to `main` or a manual run on `main` publishes a tested `sha-<full-commit>` image and updates `latest` while the commit is still the remote `main` tip. A stable release tag such as `v1.2.3` on a commit in `main` history publishes the commit image with the additional `1.2.3` tag. The workflow preserves existing commit and release tags.

The workflow needs read and write access to the GHCR package. It creates a tag after confirming its manifest is absent. If GHCR denies the lookup during initial setup, a package maintainer must provision or connect the package and grant this repository access under the package's Actions settings before publication can proceed.
