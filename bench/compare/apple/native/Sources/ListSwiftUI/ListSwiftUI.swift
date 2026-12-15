// The benchmark's list in SwiftUI, one source for macOS and iOS: a header and a plain `List`
// of 10,000 rows, each a bold "Row N" over a secondary "Item number N of 10000", 52 points
// tall. On macOS the window's content is 400x700; on iOS the list fills the screen.
import SwiftUI
#if canImport(Bench)
import Bench
#endif

let rowCount = 10_000

@main
struct ListApp: App {
    var body: some Scene {
        WindowGroup("List") {
            ListScreen()
        }
        #if os(macOS)
        .windowResizability(.contentSize)
        #endif
    }
}

struct ListScreen: View {
    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Text(verbatim: "10,000 rows")
                .font(.system(size: 16, weight: .bold))
                .padding(.horizontal, 16)
                .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
                .background(Color(white: 0.93))
            Divider()
            List(0..<rowCount, id: \.self) { i in
                RowView(i: i)
                    .listRowInsets(EdgeInsets(top: 0, leading: 16, bottom: 0, trailing: 16))
            }
            .listStyle(.plain)
            .environment(\.defaultMinListRowHeight, 52)
        }
        #if os(macOS)
        .frame(width: 400, height: 700)
        #endif
        .onAppear {
            FirstFrame.mark()
        }
    }
}

struct RowView: View {
    let i: Int

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(verbatim: "Row \(i)")
                .font(.system(size: 15, weight: .bold))
            Text(verbatim: "Item number \(i) of \(rowCount)")
                .font(.system(size: 13))
                .foregroundStyle(.secondary)
        }
        .frame(maxWidth: .infinity, minHeight: 52, alignment: .leading)
    }
}
