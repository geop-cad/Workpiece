"""Reads results/*.json and works out the aeroplane's coefficients, stability and performance."""
import json, glob, math, os, numpy as np
RHO, V, S, C, B = 1.225, 12.0, 0.2478, 0.210, 1.180
W = 1.1261 * 9.81
XCG, XLE = 245.1, 186.0
Q = 0.5 * RHO * V * V

def load(tag):
    d = json.load(open(f"results/{tag}.json"))
    ts = sorted(d["times"], key=int)
    def coeffs(t):
        f = np.array(d["times"][t]["total"]["force"]); m = np.array(d["times"][t]["total"]["moment"])
        a, b = math.radians(d["alpha"]), math.radians(d["beta"])
        wind = np.array((math.cos(a) * math.cos(b), -math.sin(b), math.sin(a) * math.cos(b)))
        drag = f @ wind
        lift_dir = np.array((-math.sin(a), 0, math.cos(a)))
        return dict(alpha=d["alpha"], beta=d["beta"], CL=f @ lift_dir / (Q * S), CD=drag / (Q * S),
                    Cm=m[1] / (Q * S * C), CY=f[1] / (Q * S),
                    Cl=-m[0] / (Q * S * B), Cn=-m[2] / (Q * S * B))      # right wing down / nose right positive
    last, prev = coeffs(ts[-1]), coeffs(ts[-2])
    last["drift"] = {k: last[k] - prev[k] for k in ("CL", "CD", "Cm")}
    last["parts"] = {n: v for n, v in d["times"][ts[-1]].items() if n != "total"}
    return last

if __name__ == "__main__":
    for f in sorted(glob.glob("results/*.json")):
        t = os.path.basename(f)[:-5]
        r = load(t)
        print(f"{t:14s} a={r['alpha']:5.1f} b={r['beta']:4.1f} CL={r['CL']:7.4f} CD={r['CD']:7.4f} L/D={r['CL']/r['CD']:6.2f} Cm={r['Cm']:8.4f} "
              f"CY={r['CY']:7.4f} Cl={r['Cl']:8.5f} Cn={r['Cn']:8.5f}  drift CL {r['drift']['CL']:+.4f} CD {r['drift']['CD']:+.4f} Cm {r['drift']['Cm']:+.4f}")
