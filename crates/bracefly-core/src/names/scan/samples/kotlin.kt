package tide

const val LIMIT = 3
typealias Rows = List<Tide>

data class Tide(val height: Double, var hour: Int = 0, plain: String) : Water(), Named

sealed interface Named { val name: String }

class Harbor<T>(private val rows: Map<String, T>) : Place("a") {
    lateinit var log: Logger
    val first: Tide? get() = null
    suspend fun <K> tides(days: Int = 3, find: (K) -> Boolean): List<Tide> {
        val local = 3
        return listOf()
    }
    companion object {
        fun of(name: String) = Harbor<Int>(mapOf())
    }
}

fun String.shout(times: Int = 1): String = this
enum class Water { HIGH, LOW }
object Home { val name = "a" }
