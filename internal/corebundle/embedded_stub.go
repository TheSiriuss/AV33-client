//go:build !portable

package corebundle

func resolveEmbeddedSingBox() (string, bool, error) {
	return "", false, nil
}
