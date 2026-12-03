import SwiftUI

@main
struct JiangeApp: App {
    var body: some Scene {
        WindowGroup {
            JiangeContainer()
                .ignoresSafeArea()
        }
    }
}

private struct JiangeContainer: UIViewRepresentable {
    func makeUIView(context: Context) -> JiangeMetalView {
        JiangeMetalView(frame: .zero)
    }

    func updateUIView(_ view: JiangeMetalView, context: Context) {
        view.setNeedsLayout()
    }

    static func dismantleUIView(_ view: JiangeMetalView, coordinator: ()) {
        view.teardown()
    }
}
