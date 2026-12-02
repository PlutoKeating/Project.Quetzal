import Foundation
import SwiftUI

@main
struct QuetzalcoatlMacApp: App {
    var body: some Scene {
        WindowGroup("GleanIt") {
            GovernanceShellView()
                .frame(minWidth: 420, minHeight: 240)
        }
        .windowResizability(.contentSize)
    }
}

/// 最小治理外壳：说明治理面在哪里，并提供一个打开本机治理面的按钮。
struct GovernanceShellView: View {
    @State private var status = ""
    @AppStorage("gleanit.theme") private var theme = "dark"
    private var morning: Bool { theme == "morning" }
    private var palette: Palette { morning ? .morning : .dark }

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            Text("GleanIt")
                .font(.system(size: 26, weight: .medium))
                .foregroundStyle(palette.ink)
            Toggle("晨光主题", isOn: Binding(get: { morning }, set: { theme = $0 ? "morning" : "dark" }))
                .tint(palette.ink)
                .accessibilityIdentifier("morning-theme")
            Text("治理面在 Web 与 Linux 上；在终端运行 qz open。")
                .foregroundStyle(palette.secondary)
            Button("打开本机治理面") {
                status = QzOpen.run()
                    ? "已请求打开本机治理面。"
                    : "没有找到 qz 命令；请在终端运行 qz open。"
            }
            .buttonStyle(PrimaryButtonStyle(palette: palette))
            .accessibilityIdentifier("open-governance")
            if !status.isEmpty {
                Text(status)
                    .foregroundStyle(palette.subtle)
            }
        }
        .padding(32)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .leading)
        .background(palette.void)
        .preferredColorScheme(morning ? .light : .dark)
    }
}

/// 设计系统的颜色（tokens/colors.css）。
struct Palette {
    let void, ink, secondary, subtle, inverse: Color

    static let dark = Palette(void: .black, ink: .white, secondary: rgb(0x8a8a8a), subtle: rgb(0xa3a3a3), inverse: .black)
    static let morning = Palette(void: rgb(0xfffcf7), ink: rgb(0x282039), secondary: rgb(0x615362), subtle: rgb(0x61545a), inverse: rgb(0xfff8ed))

    private static func rgb(_ value: UInt32) -> Color {
        Color(.sRGB, red: Double(value >> 16) / 255, green: Double((value >> 8) & 255) / 255, blue: Double(value & 255) / 255)
    }
}

/// `.qz-btn-white`：前景反相，没有阴影；按下时只改透明度。
struct PrimaryButtonStyle: ButtonStyle {
    let palette: Palette
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(.system(size: 13, weight: .medium))
            .foregroundStyle(palette.inverse)
            .padding(.vertical, 9)
            .padding(.horizontal, 18)
            .background(RoundedRectangle(cornerRadius: 8).fill(palette.ink))
            .opacity(configuration.isPressed ? 0.88 : 1)
    }
}

/// 通过 `PATH` 里的 `qz open` 打开本机治理面；找不到或启动失败返回 `false`。
enum QzOpen {
    static func run() -> Bool {
        let process = Process()
        process.executableURL = URL(fileURLWithPath: "/usr/bin/env")
        process.arguments = ["qz", "open"]
        do {
            try process.run()
            process.waitUntilExit()
            return process.terminationStatus == 0
        } catch {
            return false
        }
    }
}
