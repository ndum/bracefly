package tides

import scala.collection.mutable
import java.time.{Instant, Duration}

/** A harbor with its tides. */
class Harbor(val name: String, private var days: Int = 3) extends Place with Named {
  private val rows: List[Tide] = Nil
  var count = 0

  def tides(days: Int): List[Tide] = rows.take(days)

  def highest: Option[Tide] = {
    val sorted = rows.sortBy(_.height)
    sorted.lastOption
  }

  override def toString(): String = s"$name with $count"
}

object Harbor {
  val Limit = 3.5
  def named(name: String): Harbor = new Harbor(name)
  def apply[T](values: Seq[T])(using order: Ordering[T]): Harbor = ???
}

case class Tide(height: Double, at: Instant)

sealed trait Kind
case object High extends Kind
type Rows = List[Tide]

enum Color:
  case Red, Green

  def isWarm: Boolean = this == Red

@main def run(folder: String): Unit =
  val harbor = Harbor.named("Husum")
  for tide <- harbor.tides(3) do println(tide)
