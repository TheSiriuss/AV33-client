package corebundle

import (
	"errors"
	"os"
	"os/exec"
	"path/filepath"
	"runtime"
	"strings"
)

const Auto = "auto"

type ResolveResult struct {
	Path       string   `json:"path"`
	Source     string   `json:"source"`
	InMemory   bool     `json:"in_memory,omitempty"`
	Candidates []string `json:"candidates,omitempty"`
}

func ResolveSingBox(preferred string) (ResolveResult, error) {
	return resolveCore("sing-box", "AV33_SING_BOX", preferred)
}

func ResolveXray(preferred string) (ResolveResult, error) {
	return resolveCore("xray", "AV33_XRAY", preferred)
}

func resolveCore(coreName, envName, preferred string) (ResolveResult, error) {
	preferred = strings.TrimSpace(preferred)
	if preferred != "" && preferred != Auto && preferred != "bundled" {
		path, err := resolveExplicit(preferred, coreName)
		if err != nil {
			return ResolveResult{}, err
		}
		return ResolveResult{Path: path, Source: "explicit"}, nil
	}
	if coreName == "sing-box" {
		if path, ok, err := resolveEmbeddedSingBox(); err != nil {
			return ResolveResult{}, err
		} else if ok {
			return ResolveResult{
				Path:     path,
				Source:   "embedded",
				InMemory: strings.HasPrefix(path, "memfd://"),
			}, nil
		}
	}

	candidates := coreCandidates(coreName, envName)
	for _, candidate := range candidates {
		if fileExists(candidate) {
			return ResolveResult{Path: candidate, Source: "bundled", Candidates: candidates}, nil
		}
	}
	if path, err := exec.LookPath(BinaryName(coreName)); err == nil {
		return ResolveResult{Path: path, Source: "path", Candidates: candidates}, nil
	}
	return ResolveResult{
		Candidates: candidates,
	}, errors.New(coreName + " core not found; put it in dist/cores/" + coreName + "-" + runtime.GOOS + "-" + runtime.GOARCH + " or set an explicit path")
}

func SingBoxCandidates() []string {
	return coreCandidates("sing-box", "AV33_SING_BOX")
}

func XrayCandidates() []string {
	return coreCandidates("xray", "AV33_XRAY")
}

func coreCandidates(coreName, envName string) []string {
	name := BinaryName(coreName)
	target := runtime.GOOS + "-" + runtime.GOARCH
	var roots []string
	if env := strings.TrimSpace(os.Getenv(envName)); env != "" {
		roots = append(roots, env)
	}
	if exe, err := os.Executable(); err == nil {
		roots = append(roots, filepath.Dir(exe))
	}
	if cwd, err := os.Getwd(); err == nil {
		roots = append(roots, cwd, filepath.Join(cwd, "dist"))
	}

	seen := map[string]bool{}
	var out []string
	add := func(path string) {
		clean := filepath.Clean(path)
		if !seen[clean] {
			seen[clean] = true
			out = append(out, clean)
		}
	}
	for _, root := range expandSearchRoots(roots) {
		if root == "" {
			continue
		}
		if strings.EqualFold(filepath.Base(root), name) || fileExists(root) && !isDir(root) {
			add(root)
			continue
		}
		add(filepath.Join(root, "cores", name))
		add(filepath.Join(root, "cores", coreName+"-"+target, name))
		add(filepath.Join(root, coreName+"-"+target, name))
		add(filepath.Join(root, coreName+"-"+target))
		add(filepath.Join(root, name))
	}
	return out
}

func expandSearchRoots(roots []string) []string {
	seen := map[string]bool{}
	var out []string
	add := func(root string) {
		root = strings.TrimSpace(root)
		if root == "" {
			return
		}
		clean := filepath.Clean(root)
		if !seen[clean] {
			seen[clean] = true
			out = append(out, clean)
		}
	}
	for _, root := range roots {
		add(root)
		dir := root
		if fileExists(root) && !isDir(root) {
			dir = filepath.Dir(root)
		}
		parent := filepath.Dir(filepath.Clean(dir))
		if parent != "." && parent != dir {
			add(parent)
		}
	}
	return out
}

func BinaryName(name string) string {
	if runtime.GOOS == "windows" && !strings.HasSuffix(strings.ToLower(name), ".exe") {
		return name + ".exe"
	}
	return name
}

func resolveExplicit(preferred, coreName string) (string, error) {
	if strings.ContainsAny(preferred, `/\`) || filepath.IsAbs(preferred) {
		if fileExists(preferred) {
			return preferred, nil
		}
		return "", errors.New("explicit " + coreName + " path does not exist: " + preferred)
	}
	path, err := exec.LookPath(preferred)
	if err != nil {
		return "", err
	}
	return path, nil
}

func fileExists(path string) bool {
	info, err := os.Stat(path)
	return err == nil && !info.IsDir()
}

func isDir(path string) bool {
	info, err := os.Stat(path)
	return err == nil && info.IsDir()
}
