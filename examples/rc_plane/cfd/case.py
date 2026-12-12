"""Makes an OpenFOAM case of the aeroplane: case.py <dir> <half|full> <elevator> <rudder> <aileron>"""
import sys, os, math, subprocess, textwrap
import geom

V = 12.0
NU = 1.5e-5
CG = (0.2451, 0.0, -0.0436)

HEAD = """FoamFile {{ version 2.0; format ascii; class {cls}; object {obj}; }}
"""

def w(path, cls, obj, body):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    open(path, "w").write(HEAD.format(cls=cls, obj=obj) + textwrap.dedent(body))

def make(case, half, elevator, rudder, aileron, fine=0, nose=0):
    """`nose`: the level the cells about the wing's leading edge are refined to (0: as the wing's surface)."""
    names = geom.build(f"{case}/constant/triSurface", elevator, rudder, aileron)
    y0 = 0.0 if half else -2.4
    ny = 12 if half else 24
    w(f"{case}/system/blockMeshDict", "dictionary", "blockMeshDict", f"""
    scale 1;
    vertices ( (-2.4 {y0} -2.4) (5.6 {y0} -2.4) (5.6 2.4 -2.4) (-2.4 2.4 -2.4)
               (-2.4 {y0} 2.4) (5.6 {y0} 2.4) (5.6 2.4 2.4) (-2.4 2.4 2.4) );
    blocks ( hex (0 1 2 3 4 5 6 7) (40 {ny} 24) simpleGrading (1 1 1) );
    edges ();
    boundary (
      far {{ type patch; faces ( (0 4 7 3) (1 2 6 5) (3 7 6 2) (0 3 2 1) (4 5 6 7) {"" if half else "(0 1 5 4)"} ); }}
      {"sym { type symmetry; faces ( (0 1 5 4) ); }" if half else ""}
    );
    """)
    lv = {"wing": (5 + fine, max(6 + fine, nose)), "aileron": (6 + fine, 6 + fine), "fuselage": (5, 5 + fine), "stab": (6 + fine, 7),
          "elevator": (6 + fine, 7), "fin": (6 + fine, 7), "rudder": (6 + fine, 7)}
    geo = "\n".join(f'      {n}.stl {{ type triSurfaceMesh; name {n}; }}' for n in names)
    ref = "\n".join(f'        {n} {{ level ({lv[n][0]} {lv[n][1]}); patchInfo {{ type wall; }} }}' for n in names)
    feat = "\n".join(f'        {{ file "{n}.eMesh"; level {lv[n][1]}; }}' for n in names)
    w(f"{case}/system/snappyHexMeshDict", "dictionary", "snappyHexMeshDict", f"""
    castellatedMesh true; snap true; addLayers false;
    geometry {{
{geo}
      near {{ type searchableBox; min (-0.25 -0.75 -0.3); max (1.3 0.75 0.4); }}
      nose {{ type searchableBox; min (0.182 -0.6 -0.004); max (0.212 0.6 0.026); }}
      upper {{ type searchableBox; min (0.182 -0.6 0.0); max (0.40 0.6 0.045); }}
      wake {{ type searchableBox; min (-0.5 -1.0 -0.6); max (2.6 1.0 0.7); }}
    }}
    castellatedMeshControls {{
      maxLocalCells 3000000; maxGlobalCells 4000000; minRefinementCells 10; nCellsBetweenLevels 2;
      maxLoadUnbalance 0.2;
      features (
{feat}
      );
      refinementSurfaces {{
{ref}
      }}
      resolveFeatureAngle 30;
      refinementRegions {{ near {{ mode inside; levels ((1e15 3)); }} wake {{ mode inside; levels ((1e15 2)); }}
        {f"nose {{ mode inside; levels ((1e15 {nose})); }} upper {{ mode inside; levels ((1e15 {nose - 1})); }}" if nose else ""} }}
      locationInMesh (-1.013 0.517 1.011);
      allowFreeStandingZoneFaces true;
    }}
    snapControls {{ nSmoothPatch 3; tolerance 2.0; nSolveIter 30; nRelaxIter 5; nFeatureSnapIter 10;
      implicitFeatureSnap false; explicitFeatureSnap true; multiRegionFeatureSnap false; }}
    addLayersControls {{ relativeSizes true; layers {{}} expansionRatio 1.2; finalLayerThickness 0.5; minThickness 0.1;
      nGrow 0; featureAngle 60; nRelaxIter 3; nSmoothSurfaceNormals 1; nSmoothNormals 3; nSmoothThickness 10;
      maxFaceThicknessRatio 0.5; maxThicknessToMedialRatio 0.3; minMedialAxisAngle 90; nBufferCellsNoExtrude 0; nLayerIter 50; }}
    meshQualityControls {{ maxNonOrtho 65; maxBoundarySkewness 20; maxInternalSkewness 4; maxConcave 80; minVol 1e-13;
      minTetQuality 1e-15; minArea -1; minTwist 0.02; minDeterminant 0.001; minFaceWeight 0.05; minVolRatio 0.01;
      minTriangleTwist -1; nSmoothScale 4; errorReduction 0.75; relaxed {{ maxNonOrtho 75; }} }}
    mergeTolerance 1e-6;
    """)
    w(f"{case}/system/surfaceFeatureExtractDict", "dictionary", "surfaceFeatureExtractDict",
      "\n".join(f'{n}.stl {{ extractionMethod extractFromSurface; includedAngle 150; writeObj no; }}' for n in names) + "\n")
    w(f"{case}/system/controlDict", "dictionary", "controlDict", f"""
    application simpleFoam; startFrom latestTime; startTime 0; stopAt endTime; endTime 400; deltaT 1;
    writeControl timeStep; writeInterval 100; purgeWrite 2; writeFormat ascii; writePrecision 8;
    timeFormat general; timePrecision 6; runTimeModifiable false;
    """)
    w(f"{case}/system/fvSchemes", "dictionary", "fvSchemes", """
    ddtSchemes { default steadyState; }
    gradSchemes { default cellLimited Gauss linear 1; }
    divSchemes { default none; div(phi,U) bounded Gauss linearUpwind grad(U);
      div(phi,k) bounded Gauss upwind; div(phi,omega) bounded Gauss upwind;
      div((nuEff*dev2(T(grad(U))))) Gauss linear; }
    laplacianSchemes { default Gauss linear limited 0.5; }
    interpolationSchemes { default linear; }
    snGradSchemes { default limited 0.5; }
    wallDist { method meshWave; }
    """)
    w(f"{case}/system/fvSolution", "dictionary", "fvSolution", """
    solvers {
      p { solver GAMG; smoother GaussSeidel; tolerance 1e-7; relTol 0.05; }
      "(U|k|omega)" { solver smoothSolver; smoother symGaussSeidel; tolerance 1e-8; relTol 0.1; }
    }
    SIMPLE { nNonOrthogonalCorrectors 1; consistent yes; }
    relaxationFactors { equations { U 0.85; k 0.7; omega 0.7; } fields { p 1; } }
    """)
    w(f"{case}/system/decomposeParDict", "dictionary", "decomposeParDict", "numberOfSubdomains 2; method simple; coeffs { n (1 1 2); }\n")
    w(f"{case}/constant/transportProperties", "dictionary", "transportProperties", f"transportModel Newtonian; nu {NU};\n")
    w(f"{case}/constant/turbulenceProperties", "dictionary", "turbulenceProperties",
      "simulationType RAS; RAS { RASModel kOmegaSST; turbulence on; printCoeffs off; }\n")
    open(f"{case}/names", "w").write(" ".join(names))
    open(f"{case}/half", "w").write("1" if half else "0")

def fields(case, alpha, beta):
    """The start and boundary fields for a wind from ahead at `alpha` (nose up) and `beta` (deg; positive:
    the wind comes from starboard, so the air moves toward -y)."""
    names = open(f"{case}/names").read().split()
    half = open(f"{case}/half").read() == "1"
    a, b = math.radians(alpha), math.radians(beta)
    u = (V * math.cos(a) * math.cos(b), -V * math.sin(b), V * math.sin(a) * math.cos(b))
    k = 1.5 * (0.005 * V) ** 2
    om = k / (10 * NU)
    sym = "sym { type symmetry; }" if half else ""
    walls = lambda body: "\n".join(f"      {n} {{ {body} }}" for n in names)
    U = f"({u[0]:.6f} {u[1]:.6f} {u[2]:.6f})"
    w(f"{case}/0/U", "volVectorField", "U", f"""
    dimensions [0 1 -1 0 0 0 0]; internalField uniform {U};
    boundaryField {{ far {{ type freestreamVelocity; freestreamValue uniform {U}; value uniform {U}; }} {sym}
{walls("type noSlip;")}
    }}
    """)
    w(f"{case}/0/p", "volScalarField", "p", f"""
    dimensions [0 2 -2 0 0 0 0]; internalField uniform 0;
    boundaryField {{ far {{ type freestreamPressure; freestreamValue uniform 0; value uniform 0; }} {sym}
{walls("type zeroGradient;")}
    }}
    """)
    w(f"{case}/0/k", "volScalarField", "k", f"""
    dimensions [0 2 -2 0 0 0 0]; internalField uniform {k:.6g};
    boundaryField {{ far {{ type inletOutlet; inletValue uniform {k:.6g}; value uniform {k:.6g}; }} {sym}
{walls(f"type kqRWallFunction; value uniform {k:.6g};")}
    }}
    """)
    w(f"{case}/0/omega", "volScalarField", "omega", f"""
    dimensions [0 0 -1 0 0 0 0]; internalField uniform {om:.6g};
    boundaryField {{ far {{ type inletOutlet; inletValue uniform {om:.6g}; value uniform {om:.6g}; }} {sym}
{walls(f"type omegaWallFunction; value uniform {om:.6g};")}
    }}
    """)
    w(f"{case}/0/nut", "volScalarField", "nut", f"""
    dimensions [0 2 -1 0 0 0 0]; internalField uniform 0;
    boundaryField {{ far {{ type calculated; value uniform 0; }} {sym}
{walls("type nutkWallFunction; value uniform 0;")}
    }}
    """)

if __name__ == "__main__":
    c, mode, e, r, a = sys.argv[1], sys.argv[2], float(sys.argv[3]), float(sys.argv[4]), float(sys.argv[5])
    make(c, mode == "half", e, r, a, nose=int(sys.argv[6]) if len(sys.argv) > 6 else 0)
