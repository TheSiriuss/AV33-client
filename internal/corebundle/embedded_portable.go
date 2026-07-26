//go:build portable

package corebundle

import (
	"crypto/sha256"
	"encoding/hex"
	"fmt"
	"os"
	"path/filepath"
)

func installEmbeddedSingBox(embeddedSingBox []byte) (string, bool, error) {
	if len(embeddedSingBox) == 0 {
		return "", false, nil
	}
	if os.Getenv("AV33_ZERO_FILE_RUNTIME") == "1" {
		return "memfd://sing-box", true, nil
	}
	sum := sha256.Sum256(embeddedSingBox)
	digest := hex.EncodeToString(sum[:])
	root, err := embeddedRuntimeRoot()
	if err != nil {
		return "", false, err
	}
	dir := filepath.Join(root, "AV33", "cores", digest)
	path := filepath.Join(dir, "sing-box")
	if data, readErr := os.ReadFile(path); readErr == nil {
		current := sha256.Sum256(data)
		if current == sum {
			if err := os.Chmod(path, 0o700); err != nil {
				return "", false, fmt.Errorf("make embedded sing-box executable: %w", err)
			}
			return path, true, nil
		}
	}
	if err := os.MkdirAll(dir, 0o700); err != nil {
		return "", false, fmt.Errorf("create embedded core directory: %w", err)
	}
	if err := os.Chmod(dir, 0o700); err != nil {
		return "", false, fmt.Errorf("secure embedded core directory: %w", err)
	}
	tmp, err := os.CreateTemp(dir, ".sing-box-*")
	if err != nil {
		return "", false, fmt.Errorf("create embedded core temp file: %w", err)
	}
	tmpPath := tmp.Name()
	cleanup := true
	defer func() {
		_ = tmp.Close()
		if cleanup {
			_ = os.Remove(tmpPath)
		}
	}()
	if err := tmp.Chmod(0o700); err != nil {
		return "", false, fmt.Errorf("chmod embedded core temp file: %w", err)
	}
	if _, err := tmp.Write(embeddedSingBox); err != nil {
		return "", false, fmt.Errorf("write embedded sing-box: %w", err)
	}
	if err := tmp.Sync(); err != nil {
		return "", false, fmt.Errorf("sync embedded sing-box: %w", err)
	}
	if err := tmp.Close(); err != nil {
		return "", false, fmt.Errorf("close embedded sing-box: %w", err)
	}
	if err := os.Rename(tmpPath, path); err != nil {
		if data, readErr := os.ReadFile(path); readErr != nil || sha256.Sum256(data) != sum {
			return "", false, fmt.Errorf("install embedded sing-box: %w", err)
		}
	}
	cleanup = false
	if err := os.Chmod(path, 0o700); err != nil {
		return "", false, fmt.Errorf("make embedded sing-box executable: %w", err)
	}
	return path, true, nil
}

func embeddedRuntimeRoot() (string, error) {
	if override := os.Getenv("AV33_RUNTIME_DIR"); override != "" {
		return override, nil
	}
	if os.Geteuid() == 0 {
		return "/var/cache", nil
	}
	if cache, err := os.UserCacheDir(); err == nil && cache != "" {
		return cache, nil
	}
	if temp := os.TempDir(); temp != "" {
		return temp, nil
	}
	return "", fmt.Errorf("no writable runtime directory is available")
}
