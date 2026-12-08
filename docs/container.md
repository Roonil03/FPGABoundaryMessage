# Container image

The Linux `amd64` image includes the native C++ stream filter, the Rust command-line tools, the source tree used by the simulator and proof, and their local build dependencies. Use Bash on Linux or under WSL on Windows for the binary examples below.

## Pull or build

```sh
image=ghcr.io/roonil03/fpgaboundarymessage:workbench
docker pull "$image"
```

The `workbench` tag follows tested builds from `delivery`. Use `ghcr.io/roonil03/fpgaboundarymessage:latest` once a build from `main` has published, or `ghcr.io/roonil03/fpgaboundarymessage:sha-<full-commit>` to pull a specific commit. The workflow summary also provides a `docker pull` command pinned to the image digest. Public packages support anonymous pulls. For a private package, log in to `ghcr.io` with an account that has read access. [GitHub Container registry](https://docs.github.com/en/packages/working-with-a-github-packages-registry/working-with-the-container-registry)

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

## Run verification offline

Use the same `offline` Bash array from above. The working tree is at `/opt/boundary-gate` and belongs to root. The image runs as UID and GID `10001`. The simulation creates its scratch directory under `/tmp`, which is fresh for each invocation when using the flags above. Generation that writes files takes an explicit writable `--out-dir`.

```sh
"${offline[@]}" --entrypoint boundary-gate "$image" generate --check
"${offline[@]}" --entrypoint boundary-gate "$image" simulate --seed 17 --groups 4
"${offline[@]}" --entrypoint boundary-gate "$image" prove
```

The wide-input benchmark uses the same offline image. From the source checkout, mount the historical byte gate to compare all widths against both the original RTL and the C++ reference.

```sh
mkdir -p build
git show 17f495f:rtl/boundary_gate.sv > build/original-byte.sv
"${offline[@]}" --mount "type=bind,src=$PWD/build/original-byte.sv,dst=/opt/boundary-gate/rtl/original-byte.sv,readonly" \
  --entrypoint boundary-gate "$image" simulate --benchmark --seed 20261128 \
  --legacy-rtl rtl/original-byte.sv
```

To verify regenerated files in the same container, use the same output directory for both commands.

```sh
"${offline[@]}" --entrypoint /bin/sh "$image" -ec '
  boundary-gate generate --out-dir /tmp/generated
  boundary-gate simulate --out-dir /tmp/generated --seed 17 --groups 4
'
```

## Publishing

The Container image workflow builds and tests the image on pull requests. Pushes to `delivery` and `main` publish tested `sha-<full-commit>` images. A successful build updates `workbench` for `delivery` or `latest` for `main` while its commit is still the remote branch tip. A stable release tag such as `v1.2.3` publishes the commit image with the additional `1.2.3` tag. The workflow preserves existing commit and release tags. Once the workflow is on the default branch, maintainers can also dispatch it on `registry` or `delivery` to publish a tested commit image.
