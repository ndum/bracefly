-- A made-up file.
CREATE TABLE IF NOT EXISTS shop.items (
    id BIGINT PRIMARY KEY,
    "order" INT NOT NULL DEFAULT 0,
    `name` VARCHAR(100) UNIQUE,
    price DECIMAL(10, 2) CHECK (price > 0.5),
    created TIMESTAMP DEFAULT CURRENT_TIMESTAMP
);

/* A block
   comment. */
select i.name, count(*) as total, N'it''s'
from items i
left join orders o on o.item_id = i.id
where i.price between 1 and 1e3
  and i.name like '%a\b%' and i.id = @id or i.id = :id or i.id = $1
group by i.name
having count(*) > 10
order by total desc
limit 10;

INSERT INTO items (id, name) VALUES (1, 'one
two');

CREATE OR REPLACE FUNCTION shop.total(item_id int) RETURNS numeric AS $$
BEGIN
    RETURN (SELECT sum(price)::numeric FROM items WHERE id = item_id);
END;
$$ LANGUAGE plpgsql;
