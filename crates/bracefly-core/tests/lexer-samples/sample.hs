{-# LANGUAGE OverloadedStrings #-}
-- | Tides of a harbor
module Tides.Harbor (Harbor(..), tides, foldl') where
import qualified Data.Map.Strict as M
import Data.List (sortBy, (\\))
{- A block {- nested -}
   comment -}
data Harbor a = Harbor { name :: String, rows' :: [a] } | None deriving (Show, Eq)
newtype Metres = Metres Double
class Named t where nameOf :: t -> String
tides :: (Ord a, Num a) => Int -> Harbor a -> Maybe [a]
tides days Harbor{..} | days > 3 = Just (take days rows') | otherwise = Nothing
tides _ None = error "It's \"no\"\n"
main :: IO ()
main = do
  let xs = [x * 2 | x <- [1 .. 10], odd x]; letter = 'a'; quote' = '\''
  mapM_ (\x -> putStrLn $ show x ++ "!") xs >>= \_ -> return ()
  case xs of { [] -> pure (); (y:_) | y >= 0x1F -> print 3.5e3 }
  where go acc = if acc == 0 then id else flip const
instance Functor Harbor where fmap f h = h { rows' = map f (rows' h) }
