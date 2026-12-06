# Workbench artwork

Run `go run .` from this directory with Go 1.23 or newer to regenerate `../terrain.svg` and `../social.png`. The site build copies the checked-in assets. Asset generation is a separate authoring step.

The same heightfield supplies both images. [Michael Fogleman's `ln`](https://github.com/fogleman/ln) projects the two sets of grid lines and hides segments behind the terrain mesh. The social preview uses the Go fonts embedded in `golang.org/x/image`, so it needs no installed fonts. `go.mod` pins the renderer and drawing dependencies, and `go.sum` records their module checksums.

To check reproducibility with the same Go toolchain, pass `-out` followed by an existing empty directory on each run and compare the resulting SVG and PNG between runs.
