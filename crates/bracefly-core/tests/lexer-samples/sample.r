# A made-up file.
library(dplyr)

max.size <- 1000L
.hidden <- function(x) invisible(x)

#' Adds two numbers.
add <- function(a, b = 2.5e3, ...) {
  if (is.null(a) || !is.na(b)) {
    return(NULL)
  }
  for (i in seq_len(10)) {
    next
  }
  a + b
}

square = \(x) x^2
items$price[items$name == "a\tb"] <- NA_integer_
items %>%
  filter(price > 0.5, name %in% c('x', "y")) |>
  mutate(total = price * 2, `a name` = TRUE)
model <- lm(y ~ x, data = items)
model@slots
path <- r"(C:\new)"
text <- "one
two"
while (TRUE) break
