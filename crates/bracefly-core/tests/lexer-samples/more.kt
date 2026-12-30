class Harbor {
    var depth: Int = 0
        get() = field + 1
        set(value) {
            field = value
        }
    val isDeep get() = depth > 3
    fun run() { get("a"); set(3) }
}
