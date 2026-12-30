import Foundation

/* A made-up file. /* It nests. */ */
@MainActor
public final class Shop<T: Item>: Base, ObservableObject {
    static let maxSize = 1_000
    @Published private(set) var items: [T] = []
    weak var delegate: ShopDelegate?
    lazy var name: String = { "shop" }()

    init?(size: Int) throws {
        guard size > 0 else { return nil }
        super.init()
        self.size = size
    }

    override func close(_ force: Bool = false) async throws -> Int {
        defer { flush() }
        if items.isEmpty { return 0 }
        let names = items.filter { $0.price > 0.5 }.map(\.name)
        for case let item? in names where item.count > 1 {
            print("Hi \(item.name), \(names.joined(separator: ", "))\n\u{41}")
        }
        let raw = #"C:\new"#
        let long = """
            a \(raw) "quoted"
            """
        #if DEBUG
        assert(Thread.isMainThread)
        #endif
        if #available(macOS 27, *) {}
        switch self {
        case .open(let x): return x
        default: fallthrough
        }
    }

    func map<U>(_ f: (T) -> U) -> [U] { items.map(f) }
    var `default`: Int { get { 1 } set { value = newValue } }
}

enum Color: String { case red, green = "g" }
extension Array where Element: Equatable {}
actor Store { nonisolated let id = 1 }
