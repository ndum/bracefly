package tide.harbor
import scala.collection.mutable.{Map, ListBuffer as Rows}
/** A harbor. */
@main case class Harbor[+T <: Tide](name: String, rows: List[T] = Nil) extends Place(name), Named:
  private lazy val HIGH = 3.5e3; var count: Int = 0x1F; val letter = 'a'
  override def tides(days: Int)(using ctx: Context): Option[List[T]] = rows match
    case head :: tail if head.height > 3 => Some(tail.map(_.next).filter(row => !row.isEmpty))
    case _ => throw new Exception(s"It's $name and ${rows.length + 1} \$no")
  def shout = f"$count%2.2f" + raw"\d$name" + """a "raw" text
    over lines"""
  for i <- 0 until 3; row <- rows if i % 2 == 0 yield row
enum Water derives CanEqual { case High, Low }
extension (own: String) inline def loud: String = own.toUpperCase
trait Named { type Own; def name: String }
object Harbor { def apply[T](name: String) = new Harbor[T](name); implicit val a: Int = 3 }
/* A block /* nested */ comment */
