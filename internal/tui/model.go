package tui

import (
	"context"
	"crypto/rand"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"fmt"
	"image/color"
	"os"
	"path/filepath"
	"strings"
	"time"

	"charm.land/bubbles/v2/textinput"
	tea "charm.land/bubbletea/v2"
	"charm.land/lipgloss/v2"
	"github.com/atotto/clipboard"
)

type focusArea int

const (
	focusKey focusArea = iota
	focusServers
	focusProtocols
	focusActions
)

type session struct {
	Key        string `json:"key"`
	ServerID   string `json:"server_id"`
	ProtocolID string `json:"protocol_id"`
	DeviceID   string `json:"device_id"`
}

type Model struct {
	api          API
	statePath    string
	keyInput     textinput.Model
	servers      []Server
	serverIndex  int
	profiles     []Profile
	profileIndex int
	preferredID  string
	join         *JoinData
	joins        map[string]JoinData
	profilesByID map[string][]Profile
	status       ClientStatus
	metrics      ServerMetrics
	logs         []string
	focus        focusArea
	width        int
	height       int
	busy         string
	errorText    string
	notice       string
	deviceID     string
	active       bool
}

type joinResult struct {
	results map[string]JoinData
	err     error
}

type statusResult struct {
	status ClientStatus
	err    error
}

type connectResult statusResult

type stopResult statusResult

type metricsResult struct {
	metrics ServerMetrics
	err     error
}

type logsResult struct {
	logs ClientLogs
	err  error
}

type clipboardResult struct {
	content string
	err     error
}

var readClipboard = clipboard.ReadAll

type refreshTick struct{}

var (
	colorBackground = lipgloss.Color("#15171B")
	colorSurface    = lipgloss.Color("#20242B")
	colorSurfaceAlt = lipgloss.Color("#292E36")
	colorBorder     = lipgloss.Color("#4B5563")
	colorText       = lipgloss.Color("#F8FAFC")
	colorMuted      = lipgloss.Color("#9CA3AF")
	colorAccent     = lipgloss.Color("#5EEAD4")
	colorAccentBlue = lipgloss.Color("#38BDF8")
	colorGood       = lipgloss.Color("#4ADE80")
	colorWarn       = lipgloss.Color("#FBBF24")
	colorBad        = lipgloss.Color("#FB7185")
)

func DefaultServers() []Server {
	return []Server{
		{ID: "av33-primary", Name: "London 1Gbit", Host: "132.243.207.174", AgentURL: "https://132.243.207.174", City: "London", Country: "United Kingdom"},
		{ID: "av33-helsinki", Name: "Helsinki 1Gbit", Host: "87.58.213.64", AgentURL: "http://87.58.213.64:4833", City: "Helsinki", Country: "Finland"},
	}
}

func DefaultStatePath() string {
	if value := strings.TrimSpace(os.Getenv("AV33_TUI_STATE")); value != "" {
		return value
	}
	if isRoot() {
		return "/var/lib/av33/tui.json"
	}
	dir, err := os.UserConfigDir()
	if err != nil || dir == "" {
		dir = os.TempDir()
	}
	return filepath.Join(dir, "AV33", "tui.json")
}

func NewModel(api API, statePath string) Model {
	if statePath == "" {
		statePath = DefaultStatePath()
	}
	input := textinput.New()
	input.Prompt = ""
	input.Placeholder = "AV33-XXXX-XXXX-XXXX-XXXX-XXXX-XXXX"
	input.CharLimit = 40
	input.SetWidth(36)
	input.Focus()

	m := Model{
		api:          api,
		statePath:    statePath,
		keyInput:     input,
		servers:      DefaultServers(),
		joins:        make(map[string]JoinData),
		profilesByID: make(map[string][]Profile),
		focus:        focusKey,
		width:        118,
		height:       36,
		active:       true,
	}
	stored := loadSession(statePath)
	if stored.DeviceID == "" {
		stored.DeviceID = newDeviceID()
	}
	m.deviceID = stored.DeviceID
	m.keyInput.SetValue(formatInviteKey(stored.Key))
	for index, server := range m.servers {
		if server.ID == stored.ServerID {
			m.serverIndex = index
			break
		}
	}
	if stored.ProtocolID != "" {
		m.preferredID = stored.ProtocolID
		m.notice = "Saved protocol: " + displayProtocol(stored.ProtocolID)
	}
	return m
}

func PreviewModel(width, height int) Model {
	m := NewModel(nil, filepath.Join(os.TempDir(), "av33-tui-preview.json"))
	m.width = width
	m.height = height
	m.focus = focusServers
	m.keyInput.Blur()
	m.keyInput.SetValue("AV33-XXXX-XXXX-XXXX-XXXX-XXXX-XXXX")
	m.metrics = ServerMetrics{Up: true, PingMS: 42}
	m.status = ClientStatus{}
	m.notice = "Choose a location and protocol, then connect."
	m.logs = nil
	m.join = &JoinData{}
	m.join.Invite.ValidDaysAfter = 7
	m.join.Invite.FirstUsedAt = time.Now().Add(-18 * time.Hour).Format(time.RFC3339Nano)
	m.join.Invite.MaxDevices = 5
	m.join.Invite.DeviceCount = 2
	m.joins[m.selectedServer().ID] = *m.join
	m.profiles = []Profile{
		{ID: "vless-reality", Name: "VLESS REALITY"},
		{ID: "hysteria2", Name: "Hysteria2"},
		{ID: "trojan-anytls-shadowtls", Name: "Trojan"},
		{ID: "shadowsocks-2022", Name: "Shadowsocks 2022"},
		{ID: "amneziawg2", Name: "AmneziaWG 2"},
	}
	m.profilesByID[m.selectedServer().ID] = append([]Profile(nil), m.profiles...)
	return m
}

func PreviewLockedModel(width, height int) Model {
	m := NewModel(nil, filepath.Join(os.TempDir(), "av33-tui-preview-locked.json"))
	m.width = width
	m.height = height
	m.focus = focusKey
	m.keyInput.SetValue("AV33-XXXX-XXXX-XXXX")
	m.notice = ""
	return m
}

func (m Model) Init() tea.Cmd {
	commands := []tea.Cmd{m.statusCmd(), m.logsCmd(), m.metricsCmd(), refreshTickCmd()}
	if isCompleteInviteKey(m.keyInput.Value()) {
		commands = append(commands, m.joinCmd())
	}
	return tea.Batch(commands...)
}

func (m Model) Update(message tea.Msg) (tea.Model, tea.Cmd) {
	switch msg := message.(type) {
	case tea.WindowSizeMsg:
		m.width = msg.Width
		m.height = msg.Height
		m.keyInput.SetWidth(inviteTextWidth(msg.Width))
		return m, nil
	case tea.FocusMsg:
		m.active = true
		return m, tea.Batch(m.statusCmd(), m.metricsCmd(), m.logsCmd())
	case tea.BlurMsg:
		m.active = false
		return m, nil
	case refreshTick:
		commands := []tea.Cmd{refreshTickCmd()}
		if m.active && m.busy == "" {
			commands = append(commands, m.statusCmd(), m.metricsCmd(), m.logsCmd())
		}
		return m, tea.Batch(commands...)
	case joinResult:
		m.busy = ""
		if msg.err != nil {
			m.errorText = msg.err.Error()
			return m, nil
		}
		m.errorText = ""
		m.joins = msg.results
		m.profilesByID = make(map[string][]Profile, len(msg.results))
		for _, server := range m.servers {
			if data, ok := msg.results[server.ID]; ok {
				m.profilesByID[server.ID] = enabledProfiles(data.Profiles)
			}
		}
		m.applySelectedJoin()
		m.focus = focusServers
		m.keyInput.Blur()
		m.notice = fmt.Sprintf("Key accepted. %d locations unlocked.", len(msg.results))
		m.saveSession()
		return m, nil
	case statusResult:
		if msg.err == nil {
			m.status = msg.status
		}
		return m, nil
	case connectResult:
		if m.busy == "disconnecting" {
			return m, nil
		}
		connecting := m.busy == "connecting"
		if connecting {
			m.busy = ""
		}
		if msg.err != nil {
			if connecting {
				m.errorText = msg.err.Error()
			}
			return m, nil
		}
		m.status = msg.status
		if connecting {
			m.errorText = ""
			m.notice = "VPN connected. System tunnel is active."
		}
		return m, m.logsCmd()
	case stopResult:
		m.busy = ""
		if msg.err != nil {
			m.errorText = msg.err.Error()
			return m, nil
		}
		m.status = msg.status
		m.errorText = ""
		m.notice = "VPN disconnected."
		return m, m.logsCmd()
	case metricsResult:
		if msg.err != nil {
			m.metrics = ServerMetrics{Error: msg.err.Error()}
		} else {
			m.metrics = msg.metrics
		}
		return m, nil
	case logsResult:
		if msg.err == nil {
			m.logs = msg.logs.Lines
		}
		return m, nil
	case clipboardResult:
		if m.focus != focusKey {
			return m, nil
		}
		if msg.err != nil {
			m.errorText = "Clipboard paste failed: " + msg.err.Error()
			return m, nil
		}
		m.setInviteKey(msg.content)
		m.errorText = ""
		return m, nil
	case tea.PasteMsg:
		if m.focus == focusKey {
			m.setInviteKey(msg.Content)
			m.errorText = ""
			return m, nil
		}
	case tea.KeyPressMsg:
		key := msg.String()
		if key == "ctrl+c" {
			return m, tea.Quit
		}
		if m.focus == focusKey {
			switch key {
			case "esc", "tab":
				if m.join != nil {
					m.keyInput.Blur()
					m.focus = focusServers
				}
				return m, nil
			case "enter":
				return m.beginJoin()
			case "ctrl+v", "shift+insert":
				return m, readClipboardCmd()
			case "backspace", "ctrl+h":
				m.deleteInviteBeforeCursor()
				return m, nil
			case "delete":
				m.deleteInviteAtCursor()
				return m, nil
			}
			pressed := msg.Key()
			if key == "-" || pressed.Text == "-" || pressed.Code == '-' {
				return m, nil
			}
			var command tea.Cmd
			m.keyInput, command = m.keyInput.Update(msg)
			m.normalizeKeyInput()
			return m, command
		}

		switch key {
		case "q":
			return m, tea.Quit
		case "tab":
			if m.join == nil {
				m.focus = focusKey
				return m, m.keyInput.Focus()
			}
			m.focus = nextWorkspaceFocus(m.focus, 1)
			return m, nil
		case "shift+tab":
			if m.join == nil {
				m.focus = focusKey
				return m, m.keyInput.Focus()
			}
			m.focus = nextWorkspaceFocus(m.focus, -1)
			return m, nil
		case "i":
			if m.status.Running {
				m.notice = "Disconnect before changing the invite key."
				return m, nil
			}
			m.join = nil
			m.focus = focusKey
			return m, m.keyInput.Focus()
		case "u":
			return m.beginJoin()
		case "c":
			return m.beginConnect()
		case "d":
			return m.beginStop()
		case "r":
			return m, tea.Batch(m.statusCmd(), m.metricsCmd(), m.logsCmd())
		case "up", "k":
			m.moveSelection(-1)
			return m, nil
		case "down", "j":
			m.moveSelection(1)
			return m, nil
		case "enter":
			if m.focus == focusActions {
				if m.status.Running {
					return m.beginStop()
				}
				return m.beginConnect()
			}
		}
	}
	return m, nil
}

func (m Model) View() tea.View {
	content := m.render()
	view := tea.NewView(content)
	view.AltScreen = true
	view.ReportFocus = true
	view.WindowTitle = "AV33"
	view.BackgroundColor = colorBackground
	view.ForegroundColor = colorText
	if m.focus == focusKey {
		view.Cursor = m.keyInput.Cursor()
	}
	return view
}

func (m Model) render() string {
	width := maxInt(58, m.width)
	header := m.renderHeader(width)
	footer := m.renderFooter(width)
	availableHeight := maxInt(18, m.height-lipgloss.Height(header)-lipgloss.Height(footer))

	var body string
	if m.join == nil {
		body = m.renderLocked(width, availableHeight)
	} else {
		body = lipgloss.Place(
			width,
			availableHeight,
			lipgloss.Center,
			lipgloss.Center,
			m.renderWorkspace(width, availableHeight),
		)
	}
	return lipgloss.NewStyle().Background(colorBackground).Foreground(colorText).Width(width).Render(lipgloss.JoinVertical(lipgloss.Left, header, body, footer))
}

func (m Model) renderLocked(width, height int) string {
	panelWidth := minInt(width, 76)
	inputWidth := maxInt(34, minInt(42, panelWidth-8))
	body := []string{
		lipgloss.NewStyle().Bold(true).Foreground(colorText).Render("Enter invite key"),
		mutedStyle().Render("Hyphens are inserted automatically. Press Enter to unlock all locations."),
		"",
		m.renderAccessCompact(inputWidth),
	}
	if m.busy != "" {
		body = append(body, "", lipgloss.NewStyle().Foreground(colorWarn).Render("Unlocking London and Helsinki..."))
	}
	if m.errorText != "" {
		body = append(body, "", labelStyle().Render("ERROR"))
		body = append(body, wrapStyled(m.errorText, panelWidth-8, lipgloss.NewStyle().Foreground(colorBad))...)
	}
	if m.notice != "" {
		body = append(body, "")
		body = append(body, wrapStyled(m.notice, panelWidth-8, lipgloss.NewStyle().Foreground(colorAccent))...)
	}
	content := m.panel("ACCESS", strings.Join(body, "\n"), panelWidth, 0, true)
	return lipgloss.Place(width, height, lipgloss.Center, lipgloss.Center, content)
}

func (m Model) renderWorkspace(width, height int) string {
	access := m.renderAccessSummary(width)
	remaining := maxInt(12, height-lipgloss.Height(access)-1)
	if width < 88 {
		half := maxInt(28, (width-1)/2)
		choices := lipgloss.JoinHorizontal(
			lipgloss.Top,
			m.panel("LOCATIONS", m.renderServersCompact(), half, 0, m.focus == focusServers),
			" ",
			m.panel("PROTOCOLS", m.renderProtocols(), half, 0, m.focus == focusProtocols),
		)
		session := m.panel("CONNECTION", m.renderSessionCompact(), width, 0, m.focus == focusActions)
		return lipgloss.JoinVertical(lipgloss.Left, access, "", choices, session)
	}

	locationWidth := maxInt(30, width*29/100)
	protocolWidth := maxInt(30, width*30/100)
	connectionWidth := width - locationWidth - protocolWidth - 2
	columns := lipgloss.JoinHorizontal(
		lipgloss.Top,
		m.panel("LOCATIONS", m.renderServers(), locationWidth, remaining, m.focus == focusServers),
		" ",
		m.panel("PROTOCOLS", m.renderProtocols(), protocolWidth, remaining, m.focus == focusProtocols),
		" ",
		m.panel("CONNECTION", m.renderSession(), connectionWidth, remaining, m.focus == focusActions),
	)
	return lipgloss.JoinVertical(lipgloss.Left, access, "", columns)
}

func (m Model) renderAccessSummary(width int) string {
	access := accessLeft(m.join.Invite.FirstUsedAt, m.join.Invite.ExpiresAt, m.join.Invite.ValidDaysAfter)
	devices := "Unlimited"
	if m.join.Invite.MaxDevices > 0 {
		devices = fmt.Sprintf("%d / %d", m.join.Invite.DeviceCount, m.join.Invite.MaxDevices)
	}
	key := m.keyInput.Value()
	var content string
	if width < 88 {
		content = labelStyle().Render("KEY  ") + valueStyle().Render(key) + "\n" +
			mutedStyle().Render("ACCESS  ") + valueStyle().Render(access) +
			mutedStyle().Render("  |  DEVICES  ") + valueStyle().Render(devices)
	} else {
		content = labelStyle().Render("KEY  ") + valueStyle().Render(clampText(key, maxInt(12, width/3))) +
			mutedStyle().Render("  |  ACCESS  ") + valueStyle().Render(access) +
			mutedStyle().Render("  |  DEVICES  ") + valueStyle().Render(devices)
	}
	rule := horizontalRule(width, colorBorder)
	return lipgloss.JoinVertical(
		lipgloss.Left,
		rule,
		centerBlock(content, width),
		rule,
	)
}

func (m Model) renderHeader(width int) string {
	title := lipgloss.NewStyle().Bold(true).Foreground(colorText).Render("AV33")
	subtitle := lipgloss.NewStyle().Foreground(colorMuted).Render("  VPN client")
	state := "DISCONNECTED"
	stateColor := colorMuted
	if m.status.Running {
		state = "CONNECTED"
		stateColor = colorGood
	}
	if m.busy != "" {
		state = strings.ToUpper(m.busy) + "..."
		stateColor = colorWarn
	}
	pill := lipgloss.NewStyle().Bold(true).Foreground(stateColor).Render(state)
	center := title + subtitle
	leftPad := maxInt(1, (width-lipgloss.Width(center))/2)
	line := strings.Repeat(" ", leftPad) + center
	pillStart := width - lipgloss.Width(pill) - 1
	if current := lipgloss.Width(line); current < pillStart {
		line += strings.Repeat(" ", pillStart-current)
	} else {
		line += " "
	}
	line += pill
	return lipgloss.NewStyle().Width(width).Render(line)
}

func (m Model) renderAccess(inputWidth int) string {
	label := labelStyle().Render("INVITE KEY")
	inputModel := m.keyInput
	inputModel.SetWidth(inputWidth - 2)
	inputStyle := lipgloss.NewStyle().Background(colorSurfaceAlt).Foreground(colorText).Padding(0, 1)
	inputContent := inputModel.View()
	if m.focus != focusKey {
		inputContent = clampText(m.keyInput.Value(), inputWidth-2)
	}
	input := inputStyle.Render(inputContent)
	access := "Not unlocked"
	devices := "--"
	if m.join != nil {
		access = accessLeft(m.join.Invite.FirstUsedAt, m.join.Invite.ExpiresAt, m.join.Invite.ValidDaysAfter)
		if m.join.Invite.MaxDevices == 0 {
			devices = "Unlimited"
		} else {
			devices = fmt.Sprintf("%d / %d", m.join.Invite.DeviceCount, m.join.Invite.MaxDevices)
		}
	}
	return strings.Join([]string{
		label,
		input,
		"",
		labelStyle().Render("ACCESS LEFT"),
		valueStyle().Render(access),
		"",
		labelStyle().Render("DEVICES"),
		valueStyle().Render(devices),
	}, "\n")
}

func (m Model) renderAccessCompact(inputWidth int) string {
	fieldWidth := maxInt(34, inputWidth)
	key := clampText(m.keyInput.Value(), fieldWidth-4)
	if m.focus == focusKey {
		inputModel := m.keyInput
		inputModel.SetWidth(fieldWidth - 4)
		key = inputModel.View()
	}
	input := framedField(key, fieldWidth, m.focus == focusKey)
	access := "Locked"
	devices := "Devices --"
	if m.join != nil {
		access = accessLeft(m.join.Invite.FirstUsedAt, m.join.Invite.ExpiresAt, m.join.Invite.ValidDaysAfter)
		if m.join.Invite.MaxDevices == 0 {
			devices = "Devices unlimited"
		} else {
			devices = fmt.Sprintf("Devices %d/%d", m.join.Invite.DeviceCount, m.join.Invite.MaxDevices)
		}
	}
	status := valueStyle().Render(strings.ToUpper(access)) +
		mutedStyle().Render("  |  ") +
		valueStyle().Render(strings.ToUpper(devices))
	return strings.Join([]string{input, "", status}, "\n")
}

func inviteTextWidth(totalWidth int) int {
	return maxInt(16, minInt(34, maxInt(58, totalWidth)-10))
}

func (m Model) renderServers() string {
	rows := make([]string, 0, len(m.servers)*3)
	for index, server := range m.servers {
		selected := index == m.serverIndex
		prefix := "  "
		if selected {
			prefix = "> "
		}
		state := ""
		stateColor := colorMuted
		if selected {
			state = "checking"
			if m.metrics.Up {
				state = "up"
				stateColor = colorGood
			} else if m.metrics.Error != "" {
				state = "down"
				stateColor = colorBad
			}
		}
		name := lipgloss.NewStyle().Bold(selected).Foreground(colorText).Render(prefix + server.Name)
		location := lipgloss.NewStyle().Foreground(colorMuted).Render(server.City + " / " + shortCountry(server.Country))
		status := ""
		if state != "" {
			status = lipgloss.NewStyle().Foreground(stateColor).Render("  |  " + strings.ToUpper(state))
		}
		rows = append(rows, name, location+status)
		if index != len(m.servers)-1 {
			rows = append(rows, "")
		}
	}
	return strings.Join(rows, "\n")
}

func (m Model) renderServersCompact() string {
	rows := make([]string, 0, len(m.servers))
	for index, server := range m.servers {
		prefix := "  "
		selected := index == m.serverIndex
		if selected {
			prefix = "> "
		}
		state := ""
		stateColor := colorMuted
		if selected {
			state = "checking"
			if m.metrics.Up {
				state = "up"
				stateColor = colorGood
			} else if m.metrics.Error != "" {
				state = "down"
				stateColor = colorBad
			}
		}
		name := lipgloss.NewStyle().Bold(selected).Foreground(colorText).Render(prefix + server.City)
		status := ""
		if state != "" {
			status = lipgloss.NewStyle().Foreground(stateColor).Render("  |  " + strings.ToUpper(state))
		}
		rows = append(rows, name+status)
	}
	return strings.Join(rows, "\n")
}

func (m Model) renderProtocols() string {
	if len(m.profiles) == 0 {
		return mutedStyle().Render("Unlock the selected location\nto load its protocols.")
	}
	rows := make([]string, 0, len(m.profiles)*2)
	for index, profile := range m.profiles {
		prefix := "  "
		selected := index == m.profileIndex
		if selected {
			prefix = "> "
		}
		rows = append(rows, lipgloss.NewStyle().Bold(selected).Foreground(colorText).Render(prefix+profileDisplayName(profile)))
	}
	return strings.Join(rows, "\n")
}

func (m Model) renderSession() string {
	server := m.selectedServer()
	protocol := "--"
	if profile, ok := m.selectedProfile(); ok {
		protocol = profileDisplayName(profile)
	}
	ping := "--"
	if m.metrics.PingMS > 0 {
		ping = fmt.Sprintf("%d ms", m.metrics.PingMS)
	}
	connection := "Disconnected"
	connectionColor := colorMuted
	if m.status.Running {
		connection = "Connected"
		connectionColor = colorGood
	}
	action := "CONNECT"
	actionColor := colorAccentBlue
	if m.status.Running {
		action = "DISCONNECT"
		actionColor = colorBad
	}
	actionStyle := lipgloss.NewStyle().Bold(true).Foreground(actionColor)
	lines := []string{
		labelStyle().Render("VPN STATE"),
		lipgloss.NewStyle().Bold(true).Foreground(connectionColor).Render(connection),
		"",
		labelStyle().Render("SELECTED"),
		valueStyle().Render(server.Name),
		mutedStyle().Render(server.City + ", " + server.Country),
		"",
		labelStyle().Render("PROTOCOL / PING"),
		valueStyle().Render(protocol + "  " + ping),
		"",
		actionStyle.Render("[ " + action + " ]"),
	}
	if m.notice != "" {
		lines = append(lines, "")
		lines = append(lines, wrapStyled(m.notice, 54, lipgloss.NewStyle().Foreground(colorAccent))...)
	}
	if m.errorText != "" {
		lines = append(lines, "", labelStyle().Render("ERROR"))
		lines = append(lines, wrapStyled(m.errorText, 54, lipgloss.NewStyle().Foreground(colorBad))...)
	}
	if len(m.logs) > 0 {
		lines = append(lines, "", labelStyle().Render("LAST EVENTS"))
		start := maxInt(0, len(m.logs)-5)
		for _, line := range m.logs[start:] {
			lines = append(lines, mutedStyle().Render(clampText(strings.TrimSpace(line), 54)))
		}
	}
	return strings.Join(lines, "\n")
}

func (m Model) renderSessionCompact() string {
	server := m.selectedServer()
	protocol := "--"
	if profile, ok := m.selectedProfile(); ok {
		protocol = profileDisplayName(profile)
	}
	ping := "--"
	if m.metrics.PingMS > 0 {
		ping = fmt.Sprintf("%d ms", m.metrics.PingMS)
	}
	state := "Disconnected"
	stateColor := colorMuted
	action := "CONNECT"
	actionColor := colorAccentBlue
	if m.status.Running {
		state = "Connected"
		stateColor = colorGood
		action = "DISCONNECT"
		actionColor = colorBad
	}
	lines := []string{
		lipgloss.NewStyle().Bold(true).Foreground(stateColor).Render(state),
		mutedStyle().Render(server.City+" / "+shortCountry(server.Country)) + "  " + valueStyle().Render(ping),
		valueStyle().Render(protocol),
		lipgloss.NewStyle().Bold(true).Foreground(actionColor).Render("[ " + action + " ]"),
	}
	if message := firstNonEmpty(m.errorText, m.notice); message != "" {
		if m.errorText != "" {
			lines = append(lines, wrapStyled(message, 40, lipgloss.NewStyle().Foreground(colorBad))...)
		} else {
			lines = append(lines, lipgloss.NewStyle().Foreground(colorAccent).Render(clampText(message, 40)))
		}
	}
	return strings.Join(lines, "\n")
}

func (m Model) renderFooter(width int) string {
	if m.join == nil {
		help := "Type/paste invite key   hyphens auto-inserted   Enter unlock all locations   ctrl+c quit"
		return horizontalRule(width, colorBorder) + "\n" +
			centerLine(mutedStyle().Render(clampText(help, width-2)), width)
	}
	help := "Tab section   j/k select   i edit key   u unlock   c connect   d disconnect   r refresh   q quit"
	return horizontalRule(width, colorBorder) + "\n" +
		centerLine(mutedStyle().Render(clampText(help, width-2)), width)
}

func (m Model) panel(title, body string, width, height int, focused bool) string {
	borderColor := colorBorder
	if focused {
		borderColor = colorAccent
	}
	width = maxInt(24, width)
	innerWidth := width - 2
	bodyLines := strings.Split(body, "\n")
	bodyRows := len(bodyLines)
	if height > 0 {
		bodyRows = maxInt(4, height-4)
		if len(bodyLines) > bodyRows {
			bodyLines = bodyLines[:bodyRows]
		}
	}
	for len(bodyLines) < bodyRows {
		bodyLines = append(bodyLines, "")
	}

	border := lipgloss.NormalBorder()
	borderStyle := lipgloss.NewStyle().Foreground(borderColor)
	top := borderStyle.Render(border.TopLeft + strings.Repeat(border.Top, innerWidth) + border.TopRight)
	separator := borderStyle.Render(border.MiddleLeft + strings.Repeat(border.Top, innerWidth) + border.MiddleRight)
	bottom := borderStyle.Render(border.BottomLeft + strings.Repeat(border.Bottom, innerWidth) + border.BottomRight)
	row := func(content string) string {
		return borderStyle.Render(border.Left) +
			centerLine(content, innerWidth) +
			borderStyle.Render(border.Right)
	}

	lines := []string{
		top,
		row(lipgloss.NewStyle().Bold(true).Foreground(colorText).Render(title)),
		separator,
	}
	for _, line := range bodyLines {
		lines = append(lines, row(line))
	}
	lines = append(lines, bottom)
	return strings.Join(lines, "\n")
}

func framedField(value string, width int, focused bool) string {
	width = maxInt(12, width)
	innerWidth := width - 2
	borderColor := colorBorder
	if focused {
		borderColor = colorAccentBlue
	}
	border := lipgloss.NormalBorder()
	style := lipgloss.NewStyle().Foreground(borderColor)
	top := style.Render(border.TopLeft + strings.Repeat(border.Top, innerWidth) + border.TopRight)
	bottom := style.Render(border.BottomLeft + strings.Repeat(border.Bottom, innerWidth) + border.BottomRight)
	valueWidth := lipgloss.Width(value)
	if valueWidth > innerWidth-2 {
		value = clampText(value, innerWidth-2)
		valueWidth = lipgloss.Width(value)
	}
	middle := style.Render(border.Left) +
		" " + value + strings.Repeat(" ", maxInt(0, innerWidth-valueWidth-1)) +
		style.Render(border.Right)
	return strings.Join([]string{top, middle, bottom}, "\n")
}

func horizontalRule(width int, ruleColor color.Color) string {
	border := lipgloss.NormalBorder()
	return lipgloss.NewStyle().Foreground(ruleColor).Render(strings.Repeat(border.Top, maxInt(1, width)))
}

func centerLine(value string, width int) string {
	valueWidth := lipgloss.Width(value)
	if valueWidth >= width {
		return value
	}
	left := (width - valueWidth) / 2
	right := width - valueWidth - left
	return strings.Repeat(" ", left) + value + strings.Repeat(" ", right)
}

func centerBlock(value string, width int) string {
	lines := strings.Split(value, "\n")
	for index, line := range lines {
		lines[index] = centerLine(line, width)
	}
	return strings.Join(lines, "\n")
}

func nextWorkspaceFocus(current focusArea, direction int) focusArea {
	areas := [...]focusArea{focusServers, focusProtocols, focusActions}
	index := 0
	for candidate, area := range areas {
		if area == current {
			index = candidate
			break
		}
	}
	index = (index + direction + len(areas)) % len(areas)
	return areas[index]
}

func (m *Model) beginJoin() (tea.Model, tea.Cmd) {
	if m.busy != "" {
		return *m, nil
	}
	m.normalizeKeyInput()
	if !isCompleteInviteKey(m.keyInput.Value()) {
		m.errorText = "Enter a full invite key: AV33 plus 24 symbols. Hyphens are optional."
		return *m, nil
	}
	m.busy = "unlocking"
	m.errorText = ""
	return *m, m.joinCmd()
}

func (m *Model) beginConnect() (tea.Model, tea.Cmd) {
	if m.busy != "" {
		return *m, nil
	}
	if m.status.Running {
		m.notice = "VPN is already connected."
		return *m, nil
	}
	if m.join == nil || len(m.profiles) == 0 {
		m.errorText = "Unlock this location before connecting."
		return *m, nil
	}
	m.busy = "connecting"
	m.errorText = ""
	m.saveSession()
	return *m, m.connectCmd()
}

func (m *Model) beginStop() (tea.Model, tea.Cmd) {
	if m.busy == "disconnecting" {
		return *m, nil
	}
	m.busy = "disconnecting"
	m.errorText = ""
	return *m, m.stopCmd()
}

func (m *Model) moveSelection(delta int) {
	switch m.focus {
	case focusServers:
		if m.status.Running || len(m.servers) == 0 {
			return
		}
		m.serverIndex = wrapIndex(m.serverIndex+delta, len(m.servers))
		m.applySelectedJoin()
		m.metrics = ServerMetrics{}
		if m.join == nil {
			m.notice = "Press u to unlock all locations."
		}
		m.saveSession()
	case focusProtocols:
		if m.status.Running || len(m.profiles) == 0 {
			return
		}
		m.profileIndex = wrapIndex(m.profileIndex+delta, len(m.profiles))
		m.preferredID = m.profiles[m.profileIndex].ID
		m.saveSession()
	}
}

func (m Model) selectedServer() Server {
	if len(m.servers) == 0 {
		return Server{}
	}
	return m.servers[wrapIndex(m.serverIndex, len(m.servers))]
}

func (m Model) selectedProfile() (Profile, bool) {
	if len(m.profiles) == 0 {
		return Profile{}, false
	}
	return m.profiles[wrapIndex(m.profileIndex, len(m.profiles))], true
}

func (m *Model) applySelectedJoin() {
	server := m.selectedServer()
	if data, ok := m.joins[server.ID]; ok {
		m.join = &data
		m.profiles = append([]Profile(nil), m.profilesByID[server.ID]...)
	} else {
		m.join = nil
		m.profiles = nil
	}
	m.profileIndex = 0
	for index, profile := range m.profiles {
		if profile.ID == m.preferredID {
			m.profileIndex = index
			break
		}
	}
}

func (m Model) joinCmd() tea.Cmd {
	servers := append([]Server(nil), m.servers...)
	key := formatInviteKey(m.keyInput.Value())
	deviceID := m.deviceID
	return func() tea.Msg {
		ctx, cancel := context.WithTimeout(context.Background(), 70*time.Second)
		defer cancel()
		results := make(map[string]JoinData, len(servers))
		var failures []string
		for _, server := range servers {
			data, err := m.api.Join(ctx, server, key, deviceID)
			if err != nil {
				failures = append(failures, server.Name+": "+err.Error())
				continue
			}
			results[server.ID] = data
		}
		if len(failures) > 0 {
			return joinResult{err: fmt.Errorf("unlock failed on %d/%d locations: %s", len(failures), len(servers), strings.Join(failures, "; "))}
		}
		return joinResult{results: results}
	}
}

func (m Model) connectCmd() tea.Cmd {
	server := m.selectedServer()
	profile, _ := m.selectedProfile()
	deviceID := ""
	accessToken := ""
	if m.join != nil {
		deviceID = m.join.Device.ID
		accessToken = m.join.Device.AccessToken
	}
	return func() tea.Msg {
		ctx, cancel := context.WithTimeout(context.Background(), 70*time.Second)
		defer cancel()
		status, err := m.api.Start(ctx, server, profile, deviceID, accessToken)
		return connectResult{status: status, err: err}
	}
}

func (m Model) stopCmd() tea.Cmd {
	return func() tea.Msg {
		ctx, cancel := context.WithTimeout(context.Background(), 15*time.Second)
		defer cancel()
		status, err := m.api.Stop(ctx)
		return stopResult{status: status, err: err}
	}
}

func (m Model) statusCmd() tea.Cmd {
	return func() tea.Msg {
		ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
		defer cancel()
		status, err := m.api.Status(ctx)
		return statusResult{status: status, err: err}
	}
}

func (m Model) logsCmd() tea.Cmd {
	return func() tea.Msg {
		ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
		defer cancel()
		logs, err := m.api.Logs(ctx)
		return logsResult{logs: logs, err: err}
	}
}

func (m Model) metricsCmd() tea.Cmd {
	server := m.selectedServer()
	return func() tea.Msg {
		ctx, cancel := context.WithTimeout(context.Background(), 8*time.Second)
		defer cancel()
		metrics, err := m.api.Metrics(ctx, server)
		return metricsResult{metrics: metrics, err: err}
	}
}

func refreshTickCmd() tea.Cmd {
	return tea.Tick(15*time.Second, func(time.Time) tea.Msg { return refreshTick{} })
}

func (m *Model) saveSession() {
	stored := session{
		Key:      formatInviteKey(m.keyInput.Value()),
		ServerID: m.selectedServer().ID,
		DeviceID: m.deviceID,
	}
	if profile, ok := m.selectedProfile(); ok {
		stored.ProtocolID = profile.ID
	}
	if portableStateHost() != "" {
		_ = savePortableSession(stored)
		return
	}
	data, err := json.MarshalIndent(stored, "", "  ")
	if err != nil {
		return
	}
	if err := os.MkdirAll(filepath.Dir(m.statePath), 0o700); err != nil {
		return
	}
	tmp := m.statePath + ".tmp"
	if err := os.WriteFile(tmp, data, 0o600); err == nil {
		_ = os.Rename(tmp, m.statePath)
	}
}

func loadSession(path string) session {
	if stored, ok := loadPortableSession(); ok {
		return stored
	}
	data, err := os.ReadFile(path)
	if err != nil {
		return session{}
	}
	var stored session
	_ = json.Unmarshal(data, &stored)
	return stored
}

func enabledProfiles(profiles []Profile) []Profile {
	out := make([]Profile, 0, len(profiles))
	for _, profile := range profiles {
		if profile.IsEnabled() {
			out = append(out, profile)
		}
	}
	return out
}

func (m *Model) normalizeKeyInput() {
	value := m.keyInput.Value()
	bodyCursor := inviteBodyCharsBefore(value, m.keyInput.Position())
	formatted := formatInviteKey(value)
	if formatted != m.keyInput.Value() {
		m.keyInput.SetValue(formatted)
	}
	m.keyInput.SetCursor(inviteCursorPosition(formatted, bodyCursor))
}

func (m *Model) setInviteKey(value string) {
	m.keyInput.SetValue(formatInviteKey(value))
	m.keyInput.CursorEnd()
}

func (m *Model) deleteInviteBeforeCursor() {
	value := m.keyInput.Value()
	body := inviteBody(value)
	before := inviteBodyCharsBefore(value, m.keyInput.Position())
	if before <= 0 {
		if body == "" {
			m.keyInput.SetValue("")
			m.keyInput.SetCursor(0)
		}
		return
	}
	runes := []rune(body)
	runes = append(runes[:before-1], runes[before:]...)
	formatted := formatInviteKey(string(runes))
	m.keyInput.SetValue(formatted)
	m.keyInput.SetCursor(inviteCursorPosition(formatted, before-1))
}

func (m *Model) deleteInviteAtCursor() {
	value := m.keyInput.Value()
	body := inviteBody(value)
	at := inviteBodyCharsBefore(value, m.keyInput.Position())
	runes := []rune(body)
	if at < 0 || at >= len(runes) {
		return
	}
	runes = append(runes[:at], runes[at+1:]...)
	formatted := formatInviteKey(string(runes))
	m.keyInput.SetValue(formatted)
	m.keyInput.SetCursor(inviteCursorPosition(formatted, at))
}

func readClipboardCmd() tea.Cmd {
	return func() tea.Msg {
		content, err := readClipboard()
		return clipboardResult{content: content, err: err}
	}
}

func inviteBody(value string) string {
	upper := strings.ToUpper(strings.TrimSpace(value))
	var raw []rune
	for _, r := range upper {
		if r >= 'A' && r <= 'Z' || r >= '0' && r <= '9' {
			raw = append(raw, r)
		}
	}
	body := string(raw)
	if strings.HasPrefix(body, "AV33") {
		body = body[4:]
	}
	if len(body) > 24 {
		body = body[:24]
	}
	return body
}

func inviteBodyCharsBefore(value string, cursor int) int {
	runes := []rune(value)
	cursor = minInt(maxInt(cursor, 0), len(runes))
	rawCount := 0
	for _, r := range runes[:cursor] {
		if r >= 'A' && r <= 'Z' || r >= 'a' && r <= 'z' || r >= '0' && r <= '9' {
			rawCount++
		}
	}
	if strings.HasPrefix(strings.ToUpper(value), "AV33") {
		rawCount -= minInt(rawCount, 4)
	}
	return minInt(maxInt(rawCount, 0), len([]rune(inviteBody(value))))
}

func inviteCursorPosition(formatted string, bodyChars int) int {
	if formatted == "" {
		return 0
	}
	runes := []rune(formatted)
	bodyChars = maxInt(bodyChars, 0)
	seenPrefix := 0
	seenBody := 0
	for index, r := range runes {
		if r >= 'A' && r <= 'Z' || r >= '0' && r <= '9' {
			if seenPrefix < 4 {
				seenPrefix++
				continue
			}
			seenBody++
			if seenBody == bodyChars {
				position := index + 1
				if position < len(runes) && runes[position] == '-' {
					position++
				}
				return position
			}
		}
	}
	if bodyChars == 0 {
		return minInt(5, len(runes))
	}
	return len(runes)
}

func formatInviteKey(value string) string {
	raw := inviteBody(value)
	if raw == "" {
		return ""
	}
	parts := []string{"AV33"}
	for index := 0; index < len(raw); index += 4 {
		end := minInt(index+4, len(raw))
		parts = append(parts, raw[index:end])
	}
	return strings.Join(parts, "-")
}

func isCompleteInviteKey(value string) bool {
	return len(strings.ReplaceAll(formatInviteKey(value), "-", "")) == 28
}

func newDeviceID() string {
	if strings.TrimSpace(os.Getenv("AV33_PORTABLE_ROOT")) != "" {
		seed := ""
		for _, path := range []string{"/etc/machine-id", "/var/lib/dbus/machine-id"} {
			if data, err := os.ReadFile(path); err == nil && strings.TrimSpace(string(data)) != "" {
				seed = strings.TrimSpace(string(data))
				break
			}
		}
		if seed == "" {
			seed, _ = os.Hostname()
		}
		if seed != "" {
			digest := sha256.Sum256([]byte("av33-linux-tui\x00" + seed))
			return "linux_tui_" + hex.EncodeToString(digest[:12])
		}
	}
	var data [12]byte
	if _, err := rand.Read(data[:]); err != nil {
		return fmt.Sprintf("linux_tui_%d", time.Now().UnixNano())
	}
	return "linux_tui_" + hex.EncodeToString(data[:])
}

func accessLeft(firstUsed, expires string, days int) string {
	deadline := parseTime(expires)
	if deadline.IsZero() && days > 0 {
		if first := parseTime(firstUsed); !first.IsZero() {
			deadline = first.Add(time.Duration(days) * 24 * time.Hour)
		}
	}
	if deadline.IsZero() {
		return "Unlimited"
	}
	remaining := time.Until(deadline)
	if remaining <= 0 {
		return "Expired"
	}
	if remaining < 24*time.Hour {
		return fmt.Sprintf("%dh %dm", int(remaining.Hours()), int(remaining.Minutes())%60)
	}
	return fmt.Sprintf("%dd %dh", int(remaining.Hours()/24), int(remaining.Hours())%24)
}

func parseTime(value string) time.Time {
	parsed, _ := time.Parse(time.RFC3339Nano, strings.TrimSpace(value))
	return parsed
}

func profileDisplayName(profile Profile) string {
	if strings.TrimSpace(profile.Name) != "" {
		return profile.Name
	}
	return displayProtocol(profile.ID)
}

func displayProtocol(id string) string {
	switch id {
	case "vless-reality":
		return "VLESS REALITY"
	case "hysteria2":
		return "Hysteria2"
	case "trojan-anytls-shadowtls":
		return "Trojan"
	case "shadowsocks-2022":
		return "Shadowsocks 2022"
	case "amneziawg2":
		return "AmneziaWG 2"
	default:
		return id
	}
}

func shortCountry(country string) string {
	switch country {
	case "United Kingdom":
		return "UK"
	case "Netherlands":
		return "NL"
	default:
		return country
	}
}

func labelStyle() lipgloss.Style {
	return lipgloss.NewStyle().Foreground(colorMuted)
}

func valueStyle() lipgloss.Style {
	return lipgloss.NewStyle().Bold(true).Foreground(colorText)
}

func mutedStyle() lipgloss.Style {
	return lipgloss.NewStyle().Foreground(colorMuted)
}

func clampText(value string, width int) string {
	value = strings.ReplaceAll(value, "\t", " ")
	value = strings.Join(strings.Fields(value), " ")
	runes := []rune(value)
	if width < 4 || len(runes) <= width {
		return value
	}
	return string(runes[:width-3]) + "..."
}

func wrapStyled(value string, width int, style lipgloss.Style) []string {
	return wrapLines(value, width, func(line string) string {
		return style.Render(line)
	})
}

func wrapLines(value string, width int, render func(string) string) []string {
	value = strings.ReplaceAll(value, "\t", " ")
	words := strings.Fields(value)
	if len(words) == 0 {
		return nil
	}
	width = maxInt(12, width)
	var lines []string
	current := ""
	flush := func() {
		if current != "" {
			lines = append(lines, render(current))
			current = ""
		}
	}
	for _, word := range words {
		for lipgloss.Width(word) > width {
			flush()
			runes := []rune(word)
			cut := minInt(len(runes), width)
			lines = append(lines, render(string(runes[:cut])))
			word = string(runes[cut:])
		}
		if current == "" {
			current = word
			continue
		}
		if lipgloss.Width(current)+1+lipgloss.Width(word) > width {
			flush()
			current = word
		} else {
			current += " " + word
		}
	}
	flush()
	return lines
}

func wrapIndex(value, length int) int {
	if length <= 0 {
		return 0
	}
	value %= length
	if value < 0 {
		value += length
	}
	return value
}

func minInt(a, b int) int {
	if a < b {
		return a
	}
	return b
}

func maxInt(a, b int) int {
	if a > b {
		return a
	}
	return b
}

func firstNonEmpty(values ...string) string {
	for _, value := range values {
		if strings.TrimSpace(value) != "" {
			return value
		}
	}
	return ""
}
