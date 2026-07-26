package main

import (
	"context"
	"encoding/json"
	"errors"
	"flag"
	"fmt"
	"os"
	"os/signal"
	"strings"
	"syscall"
	"time"

	"av33/internal/portableexec"
	"av33/internal/tui"
)

var buildID = "dev"

func main() {
	requireRoot := len(os.Args) > 1 && (os.Args[1] == "connect" || os.Args[1] == "login")
	if err := portableexec.Prepare(requireRoot); err != nil {
		fmt.Fprintf(os.Stderr, "av33-cli: %v\n", err)
		os.Exit(1)
	}
	if err := run(os.Args[1:]); err != nil {
		fmt.Fprintf(os.Stderr, "av33-cli: %v\n", err)
		os.Exit(1)
	}
}

func run(args []string) error {
	if len(args) == 0 {
		return usage()
	}
	switch args[0] {
	case "help", "--help", "-h":
		printUsage(os.Stdout)
		return nil
	case "version", "--version", "-v":
		fmt.Printf("AV33 CLI %s\n", buildID)
		return nil
	case "login":
		return runLogin(args[1:])
	case "servers":
		return runServers(args[1:])
	case "profiles":
		return runProfiles(args[1:])
	case "probe":
		return runProbe(args[1:])
	case "connect":
		return runConnect(args[1:])
	default:
		return usage()
	}
}

func usage() error {
	printUsage(os.Stderr)
	return errors.New("unknown or missing command")
}

func printUsage(output *os.File) {
	fmt.Fprintln(output, "usage:")
	fmt.Fprintln(output, "  av33 login --key AV33-...")
	fmt.Fprintln(output, "  av33 servers [--key AV33-...] [--json]")
	fmt.Fprintln(output, "  av33 profiles [--key AV33-...] [--server av33-primary] [--json]")
	fmt.Fprintln(output, "  av33 probe [--server all|av33-primary] [--json]")
	fmt.Fprintln(output, "  av33 connect [--key AV33-...] [--server av33-primary] [--protocol vless-reality]")
	fmt.Fprintln(output)
	fmt.Fprintln(output, "Key priority: --key, AV33_KEY, then the key embedded in this executable.")
	fmt.Fprintln(output, "connect stays in the foreground; press Ctrl+C to disconnect cleanly.")
}

type commonFlags struct {
	key      string
	serverID string
	json     bool
}

func addCommonFlags(fs *flag.FlagSet, includeServer bool) *commonFlags {
	flags := &commonFlags{}
	fs.StringVar(&flags.key, "key", "", "invite key")
	if includeServer {
		fs.StringVar(&flags.serverID, "server", "av33-primary", "server ID, name, or city")
	}
	fs.BoolVar(&flags.json, "json", false, "print machine-readable JSON")
	return flags
}

func runLogin(args []string) error {
	fs := flag.NewFlagSet("login", flag.ContinueOnError)
	key := fs.String("key", "", "invite key")
	if err := fs.Parse(args); err != nil {
		return err
	}
	resolved := strings.TrimSpace(*key)
	if resolved == "" {
		return errors.New("--key is required")
	}
	server := tui.DefaultServers()[0]
	client := tui.NewDirectClient()
	ctx, cancel := context.WithTimeout(context.Background(), 70*time.Second)
	defer cancel()
	if _, err := client.Join(ctx, server, resolved, deviceID()); err != nil {
		return fmt.Errorf("key rejected by %s: %w", server.Name, err)
	}
	if err := tui.SaveEmbeddedKey(resolved); err != nil {
		return fmt.Errorf("key is valid but could not be stored in this executable: %w", err)
	}
	fmt.Printf("Key accepted and stored inside %s\n", portableHostLabel())
	return nil
}

func runServers(args []string) error {
	fs := flag.NewFlagSet("servers", flag.ContinueOnError)
	common := addCommonFlags(fs, false)
	if err := fs.Parse(args); err != nil {
		return err
	}
	key, err := resolveKey(common.key)
	if err != nil {
		return err
	}
	type result struct {
		ID       string `json:"id"`
		Name     string `json:"name"`
		City     string `json:"city"`
		Country  string `json:"country"`
		Profiles int    `json:"profiles"`
		Error    string `json:"error,omitempty"`
	}
	results := make([]result, 0, len(tui.DefaultServers()))
	client := tui.NewDirectClient()
	for _, server := range tui.DefaultServers() {
		ctx, cancel := context.WithTimeout(context.Background(), 70*time.Second)
		join, joinErr := client.Join(ctx, server, key, deviceID())
		cancel()
		item := result{ID: server.ID, Name: server.Name, City: server.City, Country: server.Country}
		if joinErr != nil {
			item.Error = joinErr.Error()
		} else {
			item.Profiles = len(enabledProfiles(join.Profiles))
		}
		results = append(results, item)
	}
	if common.json {
		return printJSON(results)
	}
	for _, item := range results {
		if item.Error != "" {
			fmt.Printf("%-16s %-18s unavailable: %s\n", item.ID, item.Name, item.Error)
			continue
		}
		fmt.Printf("%-16s %-18s %s, %s  %d protocols\n", item.ID, item.Name, item.City, item.Country, item.Profiles)
	}
	return nil
}

func runProfiles(args []string) error {
	fs := flag.NewFlagSet("profiles", flag.ContinueOnError)
	common := addCommonFlags(fs, true)
	if err := fs.Parse(args); err != nil {
		return err
	}
	key, err := resolveKey(common.key)
	if err != nil {
		return err
	}
	server, err := selectServer(common.serverID)
	if err != nil {
		return err
	}
	client := tui.NewDirectClient()
	ctx, cancel := context.WithTimeout(context.Background(), 70*time.Second)
	defer cancel()
	join, err := client.Join(ctx, server, key, deviceID())
	if err != nil {
		return err
	}
	profiles := enabledProfiles(join.Profiles)
	if common.json {
		return printJSON(profiles)
	}
	for _, profile := range profiles {
		fmt.Printf("%-28s %s\n", profile.ID, profile.Name)
	}
	return nil
}

func runProbe(args []string) error {
	fs := flag.NewFlagSet("probe", flag.ContinueOnError)
	serverID := fs.String("server", "all", "server ID, name, city, or all")
	jsonOutput := fs.Bool("json", false, "print machine-readable JSON")
	if err := fs.Parse(args); err != nil {
		return err
	}
	servers := tui.DefaultServers()
	if !strings.EqualFold(strings.TrimSpace(*serverID), "all") {
		server, err := selectServer(*serverID)
		if err != nil {
			return err
		}
		servers = []tui.Server{server}
	}
	type result struct {
		ID     string `json:"id"`
		Name   string `json:"name"`
		Up     bool   `json:"up"`
		PingMS int64  `json:"ping_ms,omitempty"`
		Error  string `json:"error,omitempty"`
	}
	client := tui.NewDirectClient()
	results := make([]result, 0, len(servers))
	for _, server := range servers {
		ctx, cancel := context.WithTimeout(context.Background(), 8*time.Second)
		metrics, err := client.Metrics(ctx, server)
		cancel()
		item := result{ID: server.ID, Name: server.Name, Up: metrics.Up, PingMS: metrics.PingMS}
		if err != nil {
			item.Error = err.Error()
		}
		results = append(results, item)
	}
	if *jsonOutput {
		return printJSON(results)
	}
	for _, item := range results {
		if item.Error != "" {
			fmt.Printf("[DOWN] %s: %s\n", item.Name, item.Error)
		} else {
			fmt.Printf("[UP]   %s: %d ms\n", item.Name, item.PingMS)
		}
	}
	return nil
}

func runConnect(args []string) error {
	fs := flag.NewFlagSet("connect", flag.ContinueOnError)
	common := addCommonFlags(fs, true)
	protocolID := fs.String("protocol", "vless-reality", "protocol ID or name")
	if err := fs.Parse(args); err != nil {
		return err
	}
	key, err := resolveKey(common.key)
	if err != nil {
		return err
	}
	server, err := selectServer(common.serverID)
	if err != nil {
		return err
	}
	client := tui.NewDirectClient()
	ctx, cancel := context.WithTimeout(context.Background(), 70*time.Second)
	join, err := client.Join(ctx, server, key, deviceID())
	cancel()
	if err != nil {
		return fmt.Errorf("unlock %s: %w", server.Name, err)
	}
	profile, err := selectProfile(join.Profiles, *protocolID)
	if err != nil {
		return err
	}
	startCtx, startCancel := context.WithTimeout(context.Background(), 45*time.Second)
	status, err := client.Start(startCtx, server, profile, join.Device.ID, join.Device.AccessToken)
	startCancel()
	if err != nil {
		return fmt.Errorf("start %s: %w", profile.Name, err)
	}
	if !status.Running {
		return errors.New("VPN core did not enter the running state")
	}
	fmt.Printf("Connected: %s via %s\n", server.Name, profile.Name)
	fmt.Println("Press Ctrl+C to disconnect.")

	signals := make(chan os.Signal, 1)
	signal.Notify(signals, os.Interrupt, syscall.SIGTERM)
	defer signal.Stop(signals)
	<-signals

	fmt.Println("Disconnecting...")
	stopCtx, stopCancel := context.WithTimeout(context.Background(), 10*time.Second)
	defer stopCancel()
	if _, err := client.Stop(stopCtx); err != nil {
		return err
	}
	fmt.Println("Disconnected.")
	return nil
}

func resolveKey(flagValue string) (string, error) {
	for _, candidate := range []string{flagValue, os.Getenv("AV33_KEY"), tui.EmbeddedKey()} {
		if key := strings.TrimSpace(candidate); key != "" {
			return key, nil
		}
	}
	return "", errors.New("no key configured; pass --key, set AV33_KEY, or run av33-cli login")
}

func selectServer(value string) (tui.Server, error) {
	value = strings.TrimSpace(value)
	for _, server := range tui.DefaultServers() {
		if strings.EqualFold(value, server.ID) || strings.EqualFold(value, server.Name) ||
			strings.EqualFold(value, server.City) {
			return server, nil
		}
	}
	return tui.Server{}, fmt.Errorf("unknown server %q", value)
}

func selectProfile(profiles []tui.Profile, value string) (tui.Profile, error) {
	value = strings.TrimSpace(value)
	for _, profile := range profiles {
		if profile.IsEnabled() && (strings.EqualFold(value, profile.ID) || strings.EqualFold(value, profile.Name)) {
			return profile, nil
		}
	}
	return tui.Profile{}, fmt.Errorf("protocol %q is unavailable for this key", value)
}

func enabledProfiles(profiles []tui.Profile) []tui.Profile {
	result := make([]tui.Profile, 0, len(profiles))
	for _, profile := range profiles {
		if profile.IsEnabled() {
			result = append(result, profile)
		}
	}
	return result
}

func printJSON(value any) error {
	encoder := json.NewEncoder(os.Stdout)
	encoder.SetIndent("", "  ")
	return encoder.Encode(value)
}

func deviceID() string {
	hostname, _ := os.Hostname()
	hostname = strings.TrimSpace(hostname)
	if hostname == "" {
		hostname = "linux"
	}
	return "cli-" + hostname
}

func portableHostLabel() string {
	if host := strings.TrimSpace(os.Getenv("AV33_PORTABLE_HOST")); host != "" {
		return host
	}
	return "the current executable"
}
