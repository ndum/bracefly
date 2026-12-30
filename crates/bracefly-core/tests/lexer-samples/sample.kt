package com.example.shop

import kotlinx.coroutines.flow.Flow as Stream

/** A made-up class. /* It nests. */ */
@Serializable
data class Item(val name: String, var price: Double = 0.5)

sealed interface State {
    data object Empty : State
}

class Shop<T : Any>(private val size: Int) : Base(size), Closeable by other {
    companion object {
        const val MAX_SIZE = 1_000L
    }

    val total: Int
        get() = items.size

    private val lazyName by lazy { "shop" }

    override suspend fun close(): Unit = withContext(Dispatchers.IO) {
        items.filter { it.price > 1 }.forEach { println(it.name) }
        if (closed) return@withContext
        flush()
    }

    fun <R> List<R>.second(): R? = this.getOrNull(1)
    fun String?.orDash() = this ?: "-"
    fun `a name with blanks`() {}
    inline fun <reified T> cast(value: Any): T = value as T
}

fun main(args: Array<String>) {
    val text = "Hi $name, ${args.map { it.length + 1 }}\n\u0041 $1"
    val raw = """
        ${text.trim()} \n is no escape
    """.trimIndent()
    when (val x = args.size) {
        in 1..10 -> print('x')
        !is Int -> TODO()
        else -> throw IllegalStateException(raw)
    }
    val f = fun(x: Int): Int { return x }
}
