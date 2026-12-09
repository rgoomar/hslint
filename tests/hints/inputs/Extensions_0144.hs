{-# LANGUAGE InstanceSigs #-} 
instance Eq a => Eq (T a) where 
  (==) :: T a -> T a -> Bool 
  (==) (T x) (T y) = x==y
