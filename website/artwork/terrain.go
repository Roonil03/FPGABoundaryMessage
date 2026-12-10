package main

import (
	"fmt"
	"math"
	"os"
	"strings"

	"github.com/fogleman/ln/ln"
)

const (
	plotWidth  = 780
	plotHeight = 260
	plotMargin = 12
)

type terrainPlot struct {
	profiles ln.Paths
	sections ln.Paths
}

type terrainMesh struct {
	*ln.Mesh
	lines ln.Paths
}

func (m *terrainMesh) Paths() ln.Paths { return m.lines }

// elevation shapes two crests, a forward trough and a low shoulder across the back.
func elevation(x, y float64) float64 {
	return -0.22 +
		1.58*hill(x, y, -2.72, 0.65, 1.37, 0.78) +
		1.98*hill(x, y, 2.27, -0.02, 1.32, 0.84) +
		0.84*hill(x, y, 0.43, 1.48, 1.80, 0.74) +
		0.53*hill(x, y, -4.50, -0.66, 0.98, 0.69) -
		0.40*hill(x, y, -0.56, -1.03, 1.46, 0.67) +
		0.09*math.Cos(1.4*x+0.7*y)*math.Cos(2.1*y)
}

func hill(x, y, centerX, centerY, radiusX, radiusY float64) float64 {
	dx := (x - centerX) / radiusX
	dy := (y - centerY) / radiusY
	return math.Exp(-dx*dx - dy*dy)
}

func renderTerrain() (terrainPlot, error) {
	const columns, rows = 100, 48
	var vertices [rows + 1][columns + 1]ln.Vector
	for row := range vertices {
		for column := range vertices[row] {
			x := gridPosition(column, columns, 5.65)
			y := gridPosition(row, rows, 2.2)
			vertices[row][column] = ln.Vector{X: x, Y: y, Z: elevation(x, y)}
		}
	}

	triangles := make([]*ln.Triangle, 0, columns*rows*2)
	for row := 0; row < rows; row++ {
		for column := 0; column < columns; column++ {
			a, b := vertices[row][column], vertices[row][column+1]
			c, d := vertices[row+1][column], vertices[row+1][column+1]
			triangles = append(triangles, ln.NewTriangle(a, b, c), ln.NewTriangle(b, d, c))
		}
	}

	// The small lift clears the occlusion mesh on the visible side of the surface.
	var profiles, sections ln.Paths
	for row := 0; row <= rows; row += 3 {
		path := make(ln.Path, columns+1)
		for column, point := range vertices[row] {
			path[column] = raised(point)
		}
		profiles = append(profiles, path)
	}
	for column := 0; column <= columns; column += 4 {
		path := make(ln.Path, rows+1)
		for row := range vertices {
			path[row] = raised(vertices[row][column])
		}
		sections = append(sections, path)
	}

	mesh := &terrainMesh{Mesh: ln.NewMesh(triangles)}
	scene := &ln.Scene{}
	scene.Add(mesh)
	eye := ln.Vector{X: 2.65, Y: -12.3, Z: 6.20}
	center := ln.Vector{Z: 0.44}
	up := ln.Vector{Z: 1}
	mesh.lines = profiles
	profiles = scene.Render(eye, center, up, plotWidth, plotHeight, 29, 0.1, 30, 0.028)
	mesh.lines = sections
	sections = scene.Render(eye, center, up, plotWidth, plotHeight, 29, 0.1, 30, 0.028)
	if len(profiles) == 0 || len(sections) == 0 {
		return terrainPlot{}, fmt.Errorf("terrain camera did not capture both line directions")
	}

	// Fit both line families with one uniform transform, then turn ln's upward Y
	// into downward Y for SVG and PNG coordinates.
	bounds := profiles.BoundingBox().Extend(sections.BoundingBox())
	size := bounds.Size()
	scale := min((plotWidth-2*plotMargin)/size.X, (plotHeight-2*plotMargin)/size.Y)
	center = bounds.Center()
	matrix := ln.Translate(center.MulScalar(-1)).
		Scale(ln.Vector{X: scale, Y: -scale, Z: 1}).
		Translate(ln.Vector{X: plotWidth / 2, Y: plotHeight / 2})
	return terrainPlot{profiles.Transform(matrix).Simplify(0.16), sections.Transform(matrix).Simplify(0.16)}, nil
}

func gridPosition(index, count int, halfWidth float64) float64 {
	return (2*float64(index)/float64(count) - 1) * halfWidth
}

func raised(point ln.Vector) ln.Vector {
	point.Z += 0.008
	return point
}

func writeTerrain(path string, plot terrainPlot) error {
	var svg strings.Builder
	fmt.Fprintf(&svg, "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 %d %d\" fill=\"none\">\n", plotWidth, plotHeight)
	svg.WriteString("  <g stroke-linecap=\"round\" stroke-linejoin=\"round\">\n")
	writeLines(&svg, plot.sections, "#76aa91", 0.82, 0.64)
	writeLines(&svg, plot.profiles, "#9fd9b9", 1.04, 0.86)
	svg.WriteString("  </g>\n</svg>\n")
	return os.WriteFile(path, []byte(svg.String()), 0644)
}

func writeLines(svg *strings.Builder, paths ln.Paths, stroke string, width, opacity float64) {
	fmt.Fprintf(svg, "    <path stroke=\"%s\" stroke-width=\"%.2f\" stroke-opacity=\"%.2f\" d=\"", stroke, width, opacity)
	for _, path := range paths {
		fmt.Fprintf(svg, "M%.1f %.1f", path[0].X, path[0].Y)
		for _, point := range path[1:] {
			fmt.Fprintf(svg, " %.1f %.1f", point.X, point.Y)
		}
	}
	svg.WriteString("\"/>\n")
}
